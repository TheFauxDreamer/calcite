use std::sync::atomic::{AtomicU32, Ordering};

use calcite_mod_api::host::Loaded;
use calcite_mod_api::testing::FakeServer;
use calcite_mod_api::{BossBarColor, load};

use super::*;

const HOUR: i64 = 3600;

/// The mod on a fake server, with a clock the test moves. The zone is UTC, so the reset is at 4:00 UTC.
struct Game {
    server: FakeServer,
    limits: Box<dyn Loaded>,
    now: Arc<Mutex<Moment>>,
    path: PathBuf,
}

impl Game {
    fn new(at: &str, settings: &str) -> Game {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let folder = std::env::temp_dir().join(format!("calcite-time-limit-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let path = folder.join(config::FILE);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(&path, format!("reset.timezone = \"UTC\"\n{settings}")).unwrap();
        // The clock has run for a while before anyone joins: none of that is theirs.
        let now = Arc::new(Mutex::new(Moment { calendar: at.parse().unwrap(), running: Duration::from_secs(50_000) }));
        let limits = Game::load(&path, &now);
        Game { server: FakeServer::default(), limits, now, path }
    }

    fn load(path: &std::path::Path, now: &Arc<Mutex<Moment>>) -> Box<dyn Loaded> {
        let clock = Arc::clone(now);
        load(PlayersTimeLimit::with(path.to_owned(), Box::new(move || *clock.lock().unwrap())))
    }

    /// Lets time go by without a tick, as on an empty server that sleeps.
    fn skip(&mut self, seconds: i64) {
        let mut now = self.now.lock().unwrap();
        now.running += Duration::from_secs(u64::try_from(seconds).unwrap());
        now.calendar += jiff::SignedDuration::from_secs(seconds);
    }

    /// Lets time go by with a tick after it, and everyone doing something.
    fn play(&mut self, seconds: i64) {
        self.server.idle.clear();
        self.skip(seconds);
        self.server.tick(&mut *self.limits);
    }

    /// Lets time go by, second by second, with this player doing nothing.
    fn stand(&mut self, id: PlayerId, seconds: i64) {
        for _ in 0..seconds {
            self.skip(1);
            *self.server.idle.entry(id).or_default() += Duration::from_secs(1);
            self.server.tick(&mut *self.limits);
        }
    }

    fn join(&mut self, name: &str) -> Result<PlayerId, String> {
        self.server.log_in(&mut *self.limits, name)
    }

    fn leave(&mut self, id: PlayerId) {
        self.server.log_out(&mut *self.limits, id);
    }

    fn operator(&mut self) -> PlayerId {
        let id = self.join("Op").unwrap();
        self.server.player_mut(id).op_level = 4;
        id
    }

    fn run(&mut self, id: PlayerId, line: &str) -> Result<Vec<String>, String> {
        self.server.run(&mut *self.limits, id, line)
    }

    fn said(&self, id: PlayerId) -> Vec<String> {
        self.server.messages_to(id).into_iter().map(str::to_owned).collect()
    }

    fn bar(&self, id: PlayerId) -> Option<&BossBar> {
        self.server.boss_bars.get(&(id.0 ^ BAR_IDS)).filter(|(_, viewers)| viewers.contains(&id)).map(|(bar, _)| bar)
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.path.parent().unwrap());
    }
}

// 2027-01-01 is a Friday.
const FRIDAY_EVENING: &str = "2027-01-01T18:00:00Z";
const EXPIRED: &str = "Your playtime for today is used up. You can play again after 04:00.";

#[test]
fn a_day_of_play_ends_in_a_disconnect() {
    let mut game = Game::new(FRIDAY_EVENING, "");
    let steve = game.join("Steve").unwrap();
    assert_eq!(game.said(steve), ["You have 2h of playtime left today."]);
    game.play(HOUR + 1799);
    assert_eq!(game.said(steve).len(), 1);
    assert!(game.bar(steve).is_none());

    game.play(1);
    assert_eq!(game.said(steve).last().unwrap(), "30 minutes of playtime left today.");
    let bar = game.bar(steve).unwrap();
    assert_eq!((bar.name.plain(), bar.progress), ("Time left today: 0h 30m 0s".to_owned(), 1.0));
    game.play(450);
    assert_eq!(game.bar(steve).unwrap().progress, 0.75);
    game.play(450);
    game.play(1);
    game.play(779);
    assert_eq!(game.said(steve)[2..], ["15 minutes of playtime left today.", "2 minutes of playtime left. Find a safe spot!"]);
    game.play(119);
    assert!(game.server.kicked.is_empty());
    assert_eq!(game.bar(steve).unwrap().name.plain(), "Time left today: 0h 0m 1s");
    game.play(1);
    assert_eq!(game.server.kicked, [(steve, EXPIRED.to_owned())]);
    assert!(game.server.boss_bars.is_empty());
    assert_eq!(game.said(steve).len(), 4);

    assert_eq!(game.join("Steve"), Err(EXPIRED.to_owned()));
    // Still Friday's day at 3:59, and a new one at 4:00.
    game.skip(8 * HOUR - 60);
    assert_eq!(game.join("Steve"), Err(EXPIRED.to_owned()));
    game.skip(60);
    assert_eq!(game.join("Steve"), Ok(steve));
    assert_eq!(game.said(steve).last().unwrap(), "You have 4h of playtime left today.");
}

#[test]
fn time_is_real_time_while_in_the_game() {
    let mut game = Game::new(FRIDAY_EVENING, "");
    let steve = game.join("Steve").unwrap();
    // A single slow tick counts for as long as it took.
    game.play(600);
    game.skip(30);
    game.leave(steve);
    game.skip(5 * HOUR);
    game.join("Steve").unwrap();
    assert_eq!(game.said(steve).last().unwrap(), "You have 1h 49m of playtime left today.");
    assert_eq!(game.run(steve, "plt check"), Ok(vec!["You have 1h 49m of playtime left today".to_owned()]));
}

#[test]
fn a_reset_while_playing_gives_the_new_days_time() {
    let mut game = Game::new("2027-01-02T03:50:00Z", "");
    let steve = game.join("Steve").unwrap();
    game.play(599);
    assert_eq!(game.said(steve).len(), 1);
    game.play(1);
    assert_eq!(game.said(steve)[1], "Your playtime starts afresh: 4h for today.");
}

#[test]
fn saved_time_survives_a_restart() {
    let mut game = Game::new(FRIDAY_EVENING, "");
    let steve = game.join("Steve").unwrap();
    game.play(HOUR);
    game.leave(steve);
    let saved = game.limits.save().unwrap().unwrap();
    game.limits = Game::load(&game.path, &game.now);
    game.limits.load_saved(Some(&saved)).unwrap();
    game.join("Steve").unwrap();
    assert_eq!(game.said(steve).last().unwrap(), "You have 1h of playtime left today.");
}

#[test]
fn a_day_can_be_closed_or_without_a_limit() {
    let mut game = Game::new(FRIDAY_EVENING, "daily_time.friday = 0\ndaily_time.saturday = 24\n");
    assert_eq!(game.join("Steve"), Err(EXPIRED.to_owned()));
    game.skip(10 * HOUR);
    let steve = game.join("Steve").unwrap();
    game.play(20 * HOUR);
    assert!(game.said(steve).is_empty());
    assert!(game.server.kicked.is_empty());
    assert_eq!(game.run(steve, "plt check"), Ok(vec!["You have no playtime limit today".to_owned()]));
}

#[test]
fn a_bar_shown_all_day_starts_full() {
    let mut game = Game::new(FRIDAY_EVENING, "bossbar.show_last_minutes = 1440\n");
    let steve = game.join("Steve").unwrap();
    assert_eq!(game.bar(steve).unwrap().progress, 1.0);
    game.play(HOUR);
    assert_eq!(game.bar(steve).unwrap().progress, 0.5);
    let mut game = Game::new(FRIDAY_EVENING, "bossbar.show_last_minutes = 0\n");
    let steve = game.join("Steve").unwrap();
    game.play(2 * HOUR - 1);
    assert!(game.bar(steve).is_none());
}

#[test]
fn operators_change_the_time_of_players_in_the_game_and_away() {
    let mut game = Game::new(FRIDAY_EVENING, "");
    let op = game.operator();
    let steve = game.join("Steve").unwrap();
    assert_eq!(game.run(op, "plt addtime Steve 600"), Ok(vec!["Added 10m to Steve: 2h 10m of playtime left today".to_owned()]));
    assert_eq!(game.said(steve).last().unwrap(), "You got 10m more playtime for today.");
    assert_eq!(game.run(op, "plt removetime Steve 1200"), Ok(vec!["Took 20m from Steve: 1h 50m of playtime left today".to_owned()]));
    assert_eq!(game.said(steve).last().unwrap(), "20m of playtime was taken off for today.");
    game.play(60);
    assert_eq!(game.run(op, "plt check Steve"), Ok(vec!["Steve has 1h 49m of playtime left today".to_owned()]));
    assert_eq!(
        game.run(op, "plt info Steve"),
        Ok(vec!["Steve: 1h 49m of playtime left today, 1m played, 10m taken off. Paused: no. Used up: no.".to_owned()])
    );

    // Taking more than there is leaves nothing, not a debt, and ends the visit.
    game.run(op, "plt removetime Steve 100000").unwrap();
    game.play(1);
    assert_eq!(game.server.kicked, [(steve, EXPIRED.to_owned())]);
    game.server.offline.insert("Steve".to_owned(), steve);
    assert!(game.join("Steve").is_err());
    assert_eq!(game.run(op, "plt addtime Steve 300"), Ok(vec!["Added 5m to Steve: 5m of playtime left today".to_owned()]));
    game.join("Steve").unwrap();
    assert_eq!(game.said(steve).last().unwrap(), "You have 5m of playtime left today.");
    assert_eq!(game.run(op, "plt resettime Steve"), Ok(vec!["Reset the playtime of Steve: 2h of playtime left today".to_owned()]));
    game.play(1);
    assert!(game.bar(steve).is_none());

    // Someone who never joined, and nobody at all.
    game.server.offline.insert("Alex".to_owned(), PlayerId(7));
    assert_eq!(game.run(op, "plt check Alex"), Ok(vec!["Alex has 2h of playtime left today".to_owned()]));
    assert!(game.run(op, "plt check Nobody").is_err());
    assert!(game.run(op, "plt addtime Steve 0").is_err());
}

#[test]
fn a_paused_clock_stands_still_and_limits_nothing() {
    let mut game = Game::new(FRIDAY_EVENING, "");
    let op = game.operator();
    let steve = game.join("Steve").unwrap();
    game.play(2 * HOUR - 60);
    assert!(game.bar(steve).is_some());
    game.run(op, "plt pause Op").unwrap();
    assert_eq!(game.run(op, "plt pause Steve"), Ok(vec!["Paused the playtime clock of Steve".to_owned()]));
    assert_eq!(game.said(steve).last().unwrap(), "Your playtime clock is paused.");
    game.run(op, "plt pause Steve").unwrap();
    game.play(HOUR);
    assert!(game.bar(steve).is_none());
    assert_eq!(game.run(steve, "plt check"), Ok(vec!["You have 1m of playtime left today (your clock is paused)".to_owned()]));
    game.run(op, "plt removetime Steve 60").unwrap();
    game.leave(steve);
    game.join("Steve").unwrap();
    assert_eq!(game.said(steve).last().unwrap(), "Your playtime clock is paused.");
    game.run(op, "plt addtime Steve 60").unwrap();
    game.run(op, "plt resume Steve").unwrap();
    assert_eq!(game.said(steve).last().unwrap(), "Your playtime clock is running again: 1m left today.");
    game.play(60);
    assert_eq!(game.server.kicked, [(steve, EXPIRED.to_owned())]);
}

#[test]
fn players_only_see_their_own_time_unless_permitted() {
    let mut game = Game::new(FRIDAY_EVENING, "");
    let steve = game.join("Steve").unwrap();
    game.server.player_mut(steve).op_level = 3;
    for line in ["plt check Steve", "plt info Steve", "plt addtime Steve 60", "plt removetime Steve 60", "plt resettime Steve", "plt pause Steve", "plt resume Steve", "plt reload"] {
        assert!(game.run(steve, line).unwrap_err().starts_with("Unknown"), "{line}");
    }
    assert!(game.run(steve, "plt check").is_ok());
    game.server.permissions.insert((steve, "PLimitTime.command.addtime".to_owned()), true);
    assert!(game.run(steve, "plt addtime Steve 60").is_ok());
}

#[test]
fn an_exempt_player_has_no_limit() {
    let mut game = Game::new(FRIDAY_EVENING, "daily_time.friday = 0\n");
    let steve = game.server.add_player("Steve");
    game.server.permissions.insert((steve, BYPASS.to_owned()), true);
    game.join("Steve").unwrap();
    game.play(9 * HOUR);
    assert!(game.said(steve).is_empty());
    assert!(game.server.kicked.is_empty());
    assert_eq!(game.run(steve, "plt check"), Ok(vec!["You have no playtime limit".to_owned()]));
}

#[test]
fn operators_are_limited_too() {
    let mut game = Game::new(FRIDAY_EVENING, "");
    let op = game.operator();
    game.play(2 * HOUR);
    assert_eq!(game.server.kicked, [(op, EXPIRED.to_owned())]);
}

#[test]
fn settings_reload_and_a_mistake_changes_nothing() {
    let mut game = Game::new(FRIDAY_EVENING, "bossbar.show_last_minutes = 1440\n");
    let op = game.operator();
    game.play(HOUR);
    std::fs::write(&game.path, "reset.timezone = \"UTC\"\nbossbar.show_last_minutes = 1440\nbossbar.color = \"red\"\ndaily_time.friday = 3").unwrap();
    assert_eq!(game.run(op, "plt reload"), Ok(vec!["Reloaded the playtime limits".to_owned()]));
    game.play(1);
    assert_eq!(game.bar(op).unwrap().color, BossBarColor::Red);
    assert_eq!(game.run(op, "plt check"), Ok(vec!["You have 1h 59m of playtime left today".to_owned()]));
    std::fs::write(&game.path, "daily_time.friday = 30").unwrap();
    assert!(game.run(op, "plt reload").unwrap_err().contains("friday = 30 must be from 0 to 24 hours"));
    assert_eq!(game.run(op, "plt check"), Ok(vec!["You have 1h 59m of playtime left today".to_owned()]));
}

const AFK_WARNING: &str = "Are you still there? Move within 1 minute, or you will be disconnected to save your playtime.";

#[test]
fn an_afk_player_is_warned_then_disconnected_and_their_idle_minutes_count() {
    let mut game = Game::new(FRIDAY_EVENING, "");
    let steve = game.operator();
    game.stand(steve, 539);
    assert_eq!(game.said(steve).len(), 1);
    game.stand(steve, 1);
    assert_eq!(game.said(steve)[1..], [AFK_WARNING]);
    game.stand(steve, 59);
    assert_eq!(game.said(steve).len(), 2, "one warning is enough");
    assert!(game.server.kicked.is_empty());
    game.stand(steve, 1);
    let reason = "You were AFK for 10 minutes, so you were disconnected to save your playtime. You have 1h 50m left today.";
    assert_eq!(game.server.kicked, [(steve, reason.to_owned())]);
    // Straight back in, with the ten minutes gone and a new wait.
    game.server.idle.clear();
    game.skip(HOUR);
    game.join("Op").unwrap();
    assert_eq!(game.said(steve).last().unwrap(), "You have 1h 50m of playtime left today.");
    game.stand(steve, 599);
    assert_eq!(game.server.kicked.len(), 1);
}

#[test]
fn doing_something_starts_the_wait_again() {
    let mut game = Game::new(FRIDAY_EVENING, "");
    let steve = game.join("Steve").unwrap();
    game.stand(steve, 599);
    game.play(1);
    game.stand(steve, 599);
    assert!(game.server.kicked.is_empty());
    assert_eq!(game.said(steve)[1..], [AFK_WARNING, AFK_WARNING]);
}

#[test]
fn whoever_loses_no_time_may_stand_still() {
    // Switched off, no limit today, an exempt player, and a paused clock.
    for (settings, exempt, paused) in [("afk.minutes = 0\n", false, false), ("daily_time.friday = 24\n", false, false), ("", true, false), ("", false, true)] {
        let mut game = Game::new(FRIDAY_EVENING, settings);
        let op = game.operator();
        let steve = game.join("Steve").unwrap();
        if exempt {
            game.server.permissions.insert((steve, BYPASS.to_owned()), true);
        }
        if paused {
            game.run(op, "plt pause Steve").unwrap();
        }
        let before = game.said(steve).len();
        game.stand(steve, 1200);
        assert_eq!((game.said(steve).len(), game.server.kicked.len()), (before, 0), "{settings:?} {exempt} {paused}");
        if paused {
            // The clock runs again: a warning first, not a disconnect for the time it stood still.
            game.run(op, "plt resume Steve").unwrap();
            game.stand(steve, 1);
            assert_eq!(game.said(steve).last().unwrap(), AFK_WARNING);
            game.stand(steve, 59);
            assert!(game.server.kicked.is_empty());
            game.stand(steve, 1);
            assert_eq!(game.server.kicked.len(), 1);
        }
    }
}

#[test]
fn names_complete_from_the_game_and_the_records() {
    let request = SuggestionRequest { input: "plt check s".to_owned(), start: 10, levels: Vec::new(), players: vec!["Steve".to_owned(), "Alex".to_owned()] };
    let suggested = suggest(&request, &["Steve".to_owned(), "sam".to_owned(), "Bob".to_owned()]);
    assert_eq!(suggested, Suggested { start: 10, texts: vec!["sam".to_owned(), "Steve".to_owned()] });
}

#[test]
fn the_settings_file_is_written_once() {
    let folder = std::env::temp_dir().join(format!("calcite-time-limit-{}-new", std::process::id()));
    let path = folder.join("config").join(config::FILE);
    Settings::load(&path).unwrap();
    assert!(std::fs::read_to_string(&path).unwrap().contains("saturday = 4.0"));
    std::fs::write(&path, "daily_time.monday = 1").unwrap();
    Settings::load(&path).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "daily_time.monday = 1");
    std::fs::remove_dir_all(&folder).unwrap();
}
