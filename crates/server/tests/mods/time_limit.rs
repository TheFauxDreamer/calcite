//! The daily playtime limit from joining to being turned away. The mod has no version for this Minecraft to compare with.

use std::fs;
use std::time::Duration;

use calcite_data::packets::play::clientbound as play_out;

use super::climb::{self, start};
use super::{ANSWER, Player, Server, packet_id, system_chat};

const EXPIRED: &str = "Your playtime for today is used up. You can play again after 04:00.";
const MOMENT: Duration = Duration::from_millis(400);
const DAYS: [&str; 7] = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];

/// Settings that give this many seconds on every day.
fn settings(seconds: f64) -> String {
    DAYS.iter().map(|day| format!("daily_time.{day} = {:.9}\n", seconds / 3600.0)).collect()
}

#[test]
fn a_player_out_of_time_leaves_and_stays_out() {
    let (mut server, dir) = start("-time-limit", 31800..32800, None);
    let port = server.address.port();
    let file = dir.join("config/playertimelimit.toml");
    assert!(fs::read_to_string(&file).expect("the settings were written").contains("saturday = 4.0"));

    let mut alex = Player::join(server.address, "Alex");
    alex.until_chat("of playtime left today.");
    alex.settle(MOMENT);
    let bar = |packet: &[u8]| packet_id(packet) == Some(play_out::BOSS_EVENT);
    assert!(!alex.packets.iter().any(|packet| bar(packet)), "no bar with hours left");
    // An ordinary player sees their own time and none of the operators' commands.
    alex.command("plt check");
    alex.until_chat("You have ");
    alex.command("plt addtime Alex 1000");
    alex.settle(MOMENT);

    server.console("plt check Alex");
    server.wait_for_line("Alex has ", ANSWER);
    fs::write(&file, "daily_time.monday = 99\n").unwrap();
    server.console("plt reload");
    server.wait_for_line("monday = 99 must be from 0 to 24 hours", ANSWER);
    fs::write(&file, settings(8.0)).unwrap();
    server.console("plt reload");
    server.wait_for_line("Reloaded the playtime limits", ANSWER);
    server.console("plt resettime Alex");
    server.wait_for_line("Reset the playtime of Alex: 8s", ANSWER);
    alex.until("the countdown bar", bar);
    assert_eq!(alex.until_kicked(Duration::from_secs(12)), EXPIRED);
    server.wait_for_line("Alex has used up today's playtime", ANSWER);
    server.wait_for_line("Alex left the game", ANSWER);
    drop(alex);

    // Turned away without anyone seeing them come or go.
    let mut steve = Player::join(server.address, "Steve");
    steve.settle(MOMENT);
    let quiet_from = steve.packets.len();
    let mut alex = Player::connect(server.address, "Alex");
    assert_eq!(alex.until_kicked(ANSWER), EXPIRED);
    drop(alex);
    steve.settle(MOMENT);
    let seen: Vec<_> = steve.packets[quiet_from..].iter().filter_map(|packet| super::system_chat(packet)).filter(|(line, _)| line.contains("Alex")).collect();
    assert!(seen.is_empty(), "{seen:?}");
    drop(steve);
    server.stop();

    // The time used outlasts a restart, and an operator adds more while Alex is away.
    let mut server = Server::start(&dir, port);
    let mut alex = Player::connect(server.address, "Alex");
    assert_eq!(alex.until_kicked(ANSWER), EXPIRED);
    drop(alex);
    server.console("plt info Alex");
    server.wait_for_line("Used up: yes.", ANSWER);
    server.console("plt addtime Alex 600");
    server.wait_for_line("Added 10m to Alex: 10m of playtime left today", ANSWER);
    let mut alex = Player::join(server.address, "Alex");
    alex.until_chat("You have 10m of playtime left today.");
    server.console("plt pause Alex");
    alex.until_chat("Your playtime clock is paused.");
    server.console("plt resume Alex");
    alex.until_chat("Your playtime clock is running again");

    // A ban still answers before the limit.
    server.console("plt removetime Alex 6000");
    assert_eq!(alex.until_kicked(ANSWER), EXPIRED);
    drop(alex);
    server.console("ban Alex");
    server.wait_for_line("Banned Alex", ANSWER);
    let _alex = Player::connect(server.address, "Alex");
    server.wait_for_line("lost connection: You are banned from this server.", ANSWER);
    server.stop();
    let _ = fs::remove_dir_all(&dir);
}

/// Whoever does nothing is warned and disconnected with their time still theirs; whoever does something stays.
#[test]
fn an_afk_player_is_warned_and_disconnected() {
    let (mut server, dir) = start("-afk", 32800..33800, None);
    let file = dir.join("config/playertimelimit.toml");
    // 0.1 minutes is 6 seconds, with the warning after 3.
    fs::write(&file, format!("{}afk.minutes = 0.1\nafk.warn_minutes_before = 0.05\n", settings(7200.0))).unwrap();
    server.console("plt reload");
    server.wait_for_line("Reloaded the playtime limits", ANSWER);

    let mut busy = Player::join(server.address, "Busy");
    let mut alex = Player::join(server.address, "Alex");
    alex.until_chat("Are you still there? Move within 3s,");
    busy.command("plt check");
    busy.settle(Duration::from_millis(100));
    let reason = alex.until_kicked(Duration::from_secs(10));
    assert!(reason.starts_with("You were AFK for 6s, so you were disconnected to save your playtime. You have 1h 59m"), "{reason}");
    server.wait_for_line("Alex was AFK for 6s", ANSWER);
    drop(alex);
    for _ in 0..8 {
        busy.command("plt check");
        busy.settle(Duration::from_secs(1));
    }
    let mut alex = Player::join(server.address, "Alex");
    alex.until_chat("You have 1h 59m of playtime left today.");
    // A pilot who only holds their course is not idle.
    if climb::built_in() {
        let mut nora = Player::join(server.address, "Nora");
        climb::board(&mut server, "biplane", &mut [&mut nora], [8.5, 200.0, 8.5]);
        let start = server.position(climb::FLOWN);
        nora.fly(start, [0.2, 0.0, 0.1], 200, climb::steer);
        assert!(!nora.packets.iter().any(|packet| system_chat(packet).is_some_and(|(line, _)| line.contains("Are you still there?"))), "a pilot was warned");
        server.console("plt check Nora");
        server.wait_for_line("Nora has 1h 59m", ANSWER);
    }
    server.stop();
    let _ = fs::remove_dir_all(&dir);
}
