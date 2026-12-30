//! Daily playtime limits: each player may play so long a day, set for each day of the week in
//! `config/playertimelimit.toml`. They read how much is left when they join, get warnings and a countdown bar near the
//! end, are disconnected when it runs out and cannot join again until the reset. `/plt` checks and changes it. Whoever
//! does nothing for a while is warned and disconnected too, with the rest of their time still theirs.
//!
//! It does what the Fabric mod Players Time Limit (TNTStudios, Minecraft 1.20.1) describes on its page, and shares no
//! code with it. Different here: a limit for each weekday, `/plt check` without a name for every player, and the
//! permission node `PLimitTime.bypass`, which exempts a player.
//!
//! Playtime is real time, not ticks, so a server that lags does not stretch it. The clock of a player starts as they
//! join, whatever the server did before.

mod clock;
mod config;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use calcite_mod_api::{
    ArgType, BossBar, Color, CommandContext, CommandError, CommandResult, Ctx, LogLevel, Login, Mod, Node, PlayerId, PlayerInfo, Registrar, Suggested, SuggestionRequest, Text,
};
use clock::{Moment, length};
use config::Settings;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

pub const ID: &str = "playertimelimit";
/// How often time is counted and the bar redrawn.
const STEP: Duration = Duration::from_secs(1);
const MILLIS: i64 = 1000;
/// The operator level `/plt`'s admin commands need when `permissions.toml` says nothing.
const ADMIN_LEVEL: u8 = 4;
const BYPASS: &str = "PLimitTime.bypass";
/// Above any operator's level: only a grant in `permissions.toml` exempts a player.
const BYPASS_LEVEL: u8 = 5;
/// Keeps the ids of the bars, made from the players' own, apart from other mods' bars.
const BAR_IDS: u128 = u128::from_be_bytes(*b"playertimelimit\0");

type Clock = Box<dyn Fn() -> Moment + Send>;
type PltCtx<'a> = Ctx<'a, PlayersTimeLimit>;

/// What is kept for each player, in the game or not.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Record {
    name: String,
    /// The day the time below belongs to.
    day: Date,
    used_millis: i64,
    /// Time operators added for this day, or took off.
    #[serde(default)]
    added_millis: i64,
    #[serde(default)]
    paused: bool,
}

impl Record {
    fn new(name: &str, day: Date) -> Record {
        Record { name: name.to_owned(), day, used_millis: 0, added_millis: 0, paused: false }
    }

    fn start_afresh(&mut self, day: Date) {
        self.day = day;
        self.used_millis = 0;
        self.added_millis = 0;
    }

    /// Milliseconds left on the record's day, or `None` without a limit.
    fn left(&self, settings: &Settings) -> Option<i64> {
        settings.limit(self.day.weekday()).map(|limit| limit.saturating_add(self.added_millis).saturating_sub(self.used_millis).max(0))
    }
}

/// A player in the game.
struct Session {
    /// Up to when their time is counted.
    counted: Duration,
    /// What was left then, to notice when it passes a warning.
    left: Option<i64>,
    bar: bool,
    /// When they were warned that they do nothing, until they do something again.
    afk_warned: Option<Duration>,
}

pub struct PlayersTimeLimit {
    settings: Settings,
    path: PathBuf,
    /// A problem with the settings file, to log at startup.
    problem: Option<String>,
    clock: Clock,
    records: BTreeMap<PlayerId, Record>,
    sessions: HashMap<PlayerId, Session>,
    stepped: Duration,
    /// Every recorded name, for completing commands.
    names: Arc<Mutex<Vec<String>>>,
}

impl PlayersTimeLimit {
    /// The mod with the settings from `config/playertimelimit.toml`, which is written when it does not exist.
    pub fn from_file() -> PlayersTimeLimit {
        PlayersTimeLimit::with(calcite_mod_api::config::path(config::FILE), Box::new(clock::system()))
    }

    fn with(path: PathBuf, clock: Clock) -> PlayersTimeLimit {
        let (settings, problem) = match Settings::load(&path) {
            Ok(settings) => (settings, None),
            Err(problem) => (Settings::default(), Some(problem)),
        };
        PlayersTimeLimit { settings, path, problem, clock, records: BTreeMap::new(), sessions: HashMap::new(), stepped: Duration::ZERO, names: Arc::default() }
    }
}

impl Mod for PlayersTimeLimit {
    fn id(&self) -> &'static str {
        ID
    }

    fn init(&mut self, registrar: &mut Registrar<PlayersTimeLimit>) {
        if let Some(problem) = self.problem.take() {
            registrar.log(LogLevel::Warn, format!("[{ID}] {problem}; using the default playtime limits"));
        }
        registrar.saved_data(|limits| &mut limits.records);
        registrar.on_server_started(|limits, _| limits.collect_names());
        registrar.on_allow_login(PlayersTimeLimit::refuse);
        registrar.on_player_placed(PlayersTimeLimit::joined);
        registrar.on_disconnect(|limits, ctx, player| {
            limits.count(ctx, player);
            limits.end_session(ctx, player.id);
        });
        registrar.on_end_server_tick(PlayersTimeLimit::tick);
        let names = Arc::clone(&self.names);
        registrar.command("plt", |plt| {
            let on_player = |plt: Node<PlayersTimeLimit>, name: &str, run: fn(&mut PlayersTimeLimit, &mut PltCtx<'_>, &mut CommandContext) -> CommandResult| {
                plt.literal(name, |node| node.requires_permission(permission(name), ADMIN_LEVEL).then(player_argument(&names).executes(run)))
            };
            let on_time = |plt: Node<PlayersTimeLimit>, name: &str, run: fn(&mut PlayersTimeLimit, &mut PltCtx<'_>, &mut CommandContext) -> CommandResult| {
                plt.literal(name, |node| {
                    let seconds = ArgType::Integer { min: Some(1), max: None };
                    node.requires_permission(permission(name), ADMIN_LEVEL).then(player_argument(&names).argument("seconds", seconds, |seconds| seconds.executes(run)))
                })
            };
            let plt = plt.literal("check", |check| {
                check.executes(PlayersTimeLimit::check_own).then(player_argument(&names).requires_permission(permission("check"), ADMIN_LEVEL).executes(PlayersTimeLimit::check))
            });
            let plt = on_player(plt, "info", PlayersTimeLimit::info);
            let plt = on_time(plt, "addtime", PlayersTimeLimit::add_time);
            let plt = on_time(plt, "removetime", PlayersTimeLimit::remove_time);
            let plt = on_player(plt, "resettime", PlayersTimeLimit::reset_time);
            let plt = on_player(plt, "pause", PlayersTimeLimit::pause);
            let plt = on_player(plt, "resume", PlayersTimeLimit::resume);
            plt.literal("reload", |reload| reload.requires_permission(permission("reload"), ADMIN_LEVEL).executes(PlayersTimeLimit::reload))
        });
    }
}

fn permission(command: &str) -> String {
    format!("PLimitTime.command.{command}")
}

/// A player by name, in the game or not, completed with everyone who has played.
fn player_argument(names: &Arc<Mutex<Vec<String>>>) -> Node<PlayersTimeLimit> {
    let names = Arc::clone(names);
    calcite_mod_api::argument("player", ArgType::GameProfile).suggests(move |request| suggest(request, &names.lock().unwrap_or_else(PoisonError::into_inner)))
}

fn suggest(request: &SuggestionRequest, recorded: &[String]) -> Suggested {
    let typed = request.input.get(request.start..).unwrap_or_default().to_lowercase();
    let mut texts: Vec<String> = request.players.iter().chain(recorded).filter(|name| name.to_lowercase().starts_with(&typed)).cloned().collect();
    texts.sort_unstable_by_key(|name| name.to_lowercase());
    texts.dedup();
    Suggested { start: request.start, texts }
}

/// Playing time.
impl PlayersTimeLimit {
    fn today(&self) -> Date {
        clock::play_day((self.clock)().calendar, &self.settings.zone, self.settings.reset)
    }

    /// A player's record, made when they have none, with the time of a day that is over cleared.
    fn record(&mut self, id: PlayerId, name: &str) -> &mut Record {
        let today = self.today();
        let record = self.records.entry(id).or_insert_with(|| Record::new(name, today));
        if clock::is_over(record.day, today) {
            record.start_afresh(today);
        }
        record
    }

    fn left(&mut self, id: PlayerId, name: &str) -> Option<i64> {
        let settings = self.settings.clone();
        self.record(id, name).left(&settings)
    }

    fn collect_names(&mut self) {
        *self.names.lock().unwrap_or_else(PoisonError::into_inner) = self.records.values().map(|record| record.name.clone()).collect();
    }

    fn refuse(&mut self, ctx: &mut PltCtx<'_>, login: &Login) -> Option<Text> {
        if ctx.has_permission(login.id, BYPASS, BYPASS_LEVEL) || self.record(login.id, &login.name).paused {
            return None;
        }
        (self.left(login.id, &login.name) == Some(0)).then(|| self.expired())
    }

    fn expired(&self) -> Text {
        Text::literal(self.fill(&self.settings.messages.time_expired, 0))
    }

    /// A message with its placeholders filled in.
    fn fill(&self, message: &str, millis: i64) -> String {
        message.replace("%time%", &length(seconds(millis))).replace("%reset%", &self.settings.reset_text())
    }

    /// Sends one of the messages to a player, if it says anything and they are in the game.
    fn tell(&self, ctx: &mut PltCtx<'_>, id: PlayerId, message: &str, millis: i64, color: Color) {
        if !message.is_empty() && ctx.player(id).is_some() {
            ctx.send_message(id, &Text::literal(self.fill(message, millis)).color(color));
        }
    }

    fn joined(&mut self, ctx: &mut PltCtx<'_>, player: &PlayerInfo) {
        let record = self.record(player.id, &player.name);
        let paused = record.paused;
        if record.name != player.name {
            record.name.clone_from(&player.name);
        }
        self.collect_names();
        let left = self.left(player.id, &player.name);
        self.sessions.insert(player.id, Session { counted: (self.clock)().running, left, bar: false, afk_warned: None });
        if ctx.has_permission(player.id, BYPASS, BYPASS_LEVEL) {
            return;
        }
        if paused {
            self.tell(ctx, player.id, &self.settings.messages.paused, 0, Color::Gray);
        } else if let Some(left) = left {
            self.tell(ctx, player.id, &self.settings.messages.welcome, left, Color::Gold);
            self.update_bar(ctx, player.id, Some(left));
        }
    }

    fn end_session(&mut self, ctx: &mut PltCtx<'_>, id: PlayerId) {
        self.hide_bar(ctx, id);
        self.sessions.remove(&id);
    }

    fn tick(&mut self, ctx: &mut PltCtx<'_>) {
        let now = (self.clock)().running;
        if now.saturating_sub(self.stepped) < STEP {
            return;
        }
        self.stepped = now;
        for player in ctx.players() {
            self.step(ctx, &player);
        }
    }

    /// Adds the time since the last count to a player's, unless their clock stands still.
    fn count(&mut self, ctx: &mut PltCtx<'_>, player: &PlayerInfo) {
        let now = (self.clock)().running;
        let Some(session) = self.sessions.get_mut(&player.id) else {
            return;
        };
        let played = i64::try_from(now.saturating_sub(session.counted).as_millis()).unwrap_or(i64::MAX);
        session.counted = now;
        let exempt = ctx.has_permission(player.id, BYPASS, BYPASS_LEVEL);
        // Not `record`, which would move on to a new day first and charge it with the old one's last second.
        if let Some(record) = self.records.get_mut(&player.id).filter(|record| !record.paused && !exempt) {
            record.used_millis = record.used_millis.saturating_add(played);
        }
    }

    fn step(&mut self, ctx: &mut PltCtx<'_>, player: &PlayerInfo) {
        let id = player.id;
        if !self.sessions.contains_key(&id) {
            return;
        }
        let day = self.records.get(&id).map(|record| record.day);
        self.count(ctx, player);
        let left = self.left(id, &player.name);
        let record = self.record(id, &player.name);
        let (paused, new_day) = (record.paused, day.is_some_and(|day| day != record.day));
        let before = self.sessions.get_mut(&id).and_then(|session| std::mem::replace(&mut session.left, left));
        if paused || ctx.has_permission(id, BYPASS, BYPASS_LEVEL) {
            self.hide_bar(ctx, id);
            return;
        }
        let Some(left) = left else {
            self.hide_bar(ctx, id);
            return;
        };
        if left == 0 {
            self.end_session(ctx, id);
            ctx.kick(id, &self.expired());
            ctx.info(&format!("{} has used up today's playtime", player.name));
            return;
        }
        if new_day {
            self.tell(ctx, id, &self.settings.messages.time_reset, left, Color::Gold);
        } else if let Some(before) = before {
            // The warnings run from the most time to the least: of several passed at once, the last one counts.
            let passed = self.settings.warnings.iter().rev().find(|(at, _)| before > *at && left <= *at);
            if let Some((_, message)) = passed {
                self.tell(ctx, id, message, left, Color::Yellow);
            }
        }
        self.update_bar(ctx, id, Some(left));
        self.check_afk(ctx, player, left);
    }

    /// Warns a player who does nothing, then disconnects them. Nobody goes without the warning first, so a clock that
    /// is resumed, or a shorter wait, never catches a player who stood still before it.
    fn check_afk(&mut self, ctx: &mut PltCtx<'_>, player: &PlayerInfo, left: i64) {
        let afk = &self.settings.afk;
        let (Some(after), Some(idle), Some(session)) = (afk.after, ctx.idle_time(player.id), self.sessions.get_mut(&player.id)) else {
            return;
        };
        let idle = i64::try_from(idle.as_millis()).unwrap_or(i64::MAX);
        if idle < after - afk.warn_before {
            session.afk_warned = None;
            return;
        }
        let now = (self.clock)().running;
        let new = session.afk_warned.is_none();
        let warned = *session.afk_warned.get_or_insert(now);
        let fill = |message: &str| message.replace("%afk%", &minutes(after)).replace("%soon%", &minutes(afk.warn_before));
        if idle >= after && now.saturating_sub(warned) >= Duration::from_millis(afk.warn_before.unsigned_abs()) {
            let reason = self.fill(&fill(&afk.message), left);
            self.end_session(ctx, player.id);
            ctx.kick(player.id, &Text::literal(reason));
            ctx.info(&format!("{} was AFK for {}", player.name, minutes(after)));
        } else if new && afk.warn_before > 0 {
            self.tell(ctx, player.id, &fill(&afk.warning), left, Color::Yellow);
        }
    }

    /// Draws the countdown bar, or takes it away when there is more time left than it shows.
    fn update_bar(&mut self, ctx: &mut PltCtx<'_>, id: PlayerId, left: Option<i64>) {
        let from = self.settings.bar_from;
        let Some(left) = left.filter(|left| *left <= from && from > 0) else {
            self.hide_bar(ctx, id);
            return;
        };
        let Some(session) = self.sessions.get_mut(&id) else {
            return;
        };
        let new = !std::mem::replace(&mut session.bar, true);
        let total = seconds(left);
        let name = self
            .settings
            .bar_message
            .replace("%hours%", &(total / 3600).to_string())
            .replace("%minutes%", &(total / 60 % 60).to_string())
            .replace("%seconds%", &(total % 60).to_string());
        // A bar shown all day long is full at the day's limit, not at 24 hours.
        let limit = self.records.get(&id).and_then(|record| self.settings.limit(record.day.weekday()));
        let full = limit.map_or(from, |limit| limit.clamp(1, from));
        let bar = BossBar {
            name: Text::literal(name),
            progress: (left as f32 / full as f32).clamp(0.0, 1.0),
            color: self.settings.bar_color,
            visible: true,
            darken_screen: false,
            play_music: false,
            create_fog: false,
        };
        let viewers: &[(PlayerId, bool)] = if new { &[(id, true)] } else { &[] };
        ctx.show_boss_bar(id.0 ^ BAR_IDS, &bar, viewers);
    }

    fn hide_bar(&mut self, ctx: &mut PltCtx<'_>, id: PlayerId) {
        if let Some(session) = self.sessions.get_mut(&id)
            && std::mem::take(&mut session.bar)
        {
            ctx.remove_boss_bar(id.0 ^ BAR_IDS);
        }
    }
}

/// Whole seconds, a started one counting: the bar reaches 0 as the time does.
fn seconds(millis: i64) -> i64 {
    millis.max(0).saturating_add(MILLIS - 1) / MILLIS
}

/// `1 minute`, `10 minutes`, or `1m 30s` when it isn't whole minutes.
fn minutes(millis: i64) -> String {
    match (millis / MILLIS / 60, millis % (60 * MILLIS)) {
        (1, 0) => "1 minute".to_owned(),
        (whole, 0) => format!("{whole} minutes"),
        _ => length(seconds(millis)),
    }
}

/// The commands.
impl PlayersTimeLimit {
    /// The players a command names, each with their name: from the game, the records, or as typed.
    fn targets(&self, ctx: &mut PltCtx<'_>, context: &CommandContext) -> Result<Vec<(PlayerId, String)>, CommandError> {
        let typed = context.input.split_whitespace().skip_while(|word| !word.ends_with("plt")).nth(2).unwrap_or_default();
        let players = context.players("player")?;
        Ok(players
            .iter()
            .map(|id| {
                let known = ctx.player(*id).map(|player| player.name).or_else(|| self.records.get(id).map(|record| record.name.clone()));
                (*id, known.unwrap_or_else(|| typed.to_owned()))
            })
            .collect())
    }

    /// `1h 30m left today`, or why there is nothing to count.
    fn describe(&mut self, ctx: &mut PltCtx<'_>, id: PlayerId, name: &str) -> String {
        if ctx.has_permission(id, BYPASS, BYPASS_LEVEL) {
            return "no playtime limit".to_owned();
        }
        match self.left(id, name) {
            None => "no playtime limit today".to_owned(),
            Some(left) => format!("{} of playtime left today", length(seconds(left))),
        }
    }

    fn check_own(&mut self, ctx: &mut PltCtx<'_>, context: &mut CommandContext) -> CommandResult {
        let id = context.player_source()?;
        let name = context.source.name.clone();
        let paused = if self.record(id, &name).paused { " (your clock is paused)" } else { "" };
        let left = self.describe(ctx, id, &name);
        context.reply(Text::literal(format!("You have {left}{paused}")).color(Color::Gold));
        Ok(1)
    }

    fn check(&mut self, ctx: &mut PltCtx<'_>, context: &mut CommandContext) -> CommandResult {
        let targets = self.targets(ctx, context)?;
        for (id, name) in &targets {
            let left = self.describe(ctx, *id, name);
            context.reply(format!("{name} has {left}"));
        }
        Ok(count(&targets))
    }

    fn info(&mut self, ctx: &mut PltCtx<'_>, context: &mut CommandContext) -> CommandResult {
        let targets = self.targets(ctx, context)?;
        for (id, name) in &targets {
            let left = self.describe(ctx, *id, name);
            let used_up = !ctx.has_permission(*id, BYPASS, BYPASS_LEVEL) && self.left(*id, name) == Some(0);
            let record = self.record(*id, name);
            let used = length(record.used_millis / MILLIS);
            let added = match record.added_millis / MILLIS {
                0 => String::new(),
                added if added > 0 => format!(", {} added", length(added)),
                removed => format!(", {} taken off", length(-removed)),
            };
            context.reply(format!("{name}: {left}, {used} played{added}. Paused: {}. Used up: {}.", yes_no(record.paused), yes_no(used_up)));
        }
        Ok(count(&targets))
    }

    fn add_time(&mut self, ctx: &mut PltCtx<'_>, context: &mut CommandContext) -> CommandResult {
        self.change_time(ctx, context, true)
    }

    fn remove_time(&mut self, ctx: &mut PltCtx<'_>, context: &mut CommandContext) -> CommandResult {
        self.change_time(ctx, context, false)
    }

    fn change_time(&mut self, ctx: &mut PltCtx<'_>, context: &mut CommandContext, add: bool) -> CommandResult {
        let change = i64::from(context.integer("seconds")?) * MILLIS;
        let targets = self.targets(ctx, context)?;
        for (id, name) in &targets {
            // Time past the limit, or already below nothing, is not owed: what is added is always there to play.
            let left = self.left(*id, name).unwrap_or(0);
            let weekday = self.record(*id, name).day.weekday();
            let limit = self.settings.limit(weekday).unwrap_or(0);
            let record = self.record(*id, name);
            let wanted = if add { left.saturating_add(change) } else { left.saturating_sub(change).max(0) };
            record.added_millis = wanted.saturating_add(record.used_millis).saturating_sub(limit);
            let message = if add { &self.settings.messages.time_added } else { &self.settings.messages.time_removed };
            self.tell(ctx, *id, message, change, Color::Gold);
            let left = self.describe(ctx, *id, name);
            let (verb, link) = if add { ("Added", "to") } else { ("Took", "from") };
            context.reply_to_ops(format!("{verb} {} {link} {name}: {left}", length(seconds(change))));
        }
        Ok(count(&targets))
    }

    fn reset_time(&mut self, ctx: &mut PltCtx<'_>, context: &mut CommandContext) -> CommandResult {
        let targets = self.targets(ctx, context)?;
        for (id, name) in &targets {
            let record = self.record(*id, name);
            record.start_afresh(record.day);
            if let Some(left) = self.left(*id, name) {
                self.tell(ctx, *id, &self.settings.messages.time_reset, left, Color::Gold);
            }
            let left = self.describe(ctx, *id, name);
            context.reply_to_ops(format!("Reset the playtime of {name}: {left}"));
        }
        Ok(count(&targets))
    }

    fn pause(&mut self, ctx: &mut PltCtx<'_>, context: &mut CommandContext) -> CommandResult {
        self.set_paused(ctx, context, true)
    }

    fn resume(&mut self, ctx: &mut PltCtx<'_>, context: &mut CommandContext) -> CommandResult {
        self.set_paused(ctx, context, false)
    }

    fn set_paused(&mut self, ctx: &mut PltCtx<'_>, context: &mut CommandContext, paused: bool) -> CommandResult {
        let targets = self.targets(ctx, context)?;
        let mut changed = 0;
        for (id, name) in &targets {
            if self.record(*id, name).paused == paused {
                context.fail(format!("The playtime clock of {name} is {}", if paused { "already paused" } else { "not paused" }));
                continue;
            }
            if let Some(player) = ctx.player(*id) {
                self.count(ctx, &player);
            }
            self.record(*id, name).paused = paused;
            let left = self.left(*id, name).unwrap_or(0);
            let message = if paused { &self.settings.messages.paused } else { &self.settings.messages.resumed };
            self.tell(ctx, *id, message, left, Color::Gold);
            context.reply_to_ops(format!("{} the playtime clock of {name}", if paused { "Paused" } else { "Resumed" }));
            changed += 1;
        }
        Ok(changed)
    }

    fn reload(&mut self, ctx: &mut PltCtx<'_>, context: &mut CommandContext) -> CommandResult {
        self.settings = Settings::load(&self.path).map_err(|problem| CommandError::new(format!("Kept the old settings: {problem}")))?;
        // The bars come back within a second, in the new color.
        let shown: Vec<PlayerId> = self.sessions.keys().copied().collect();
        for id in shown {
            self.hide_bar(ctx, id);
        }
        context.reply_to_ops("Reloaded the playtime limits");
        Ok(1)
    }
}

fn count(targets: &[(PlayerId, String)]) -> i32 {
    i32::try_from(targets.len()).unwrap_or(i32::MAX)
}

fn yes_no(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

#[cfg(test)]
mod tests;
