//! Leaving a seat of Sit's other than by standing up. The mod keeps such a seat, and its block taken, until a restart;
//! Calcite clears it, so no Fabric server says what should happen.

use std::fs;
use std::time::Duration;

use calcite_data::Direction;
use calcite_protocol::play::{self, BlockHit, UseItemOnRequest};

use super::climb::start;
use super::{ANSWER, Player, Server};

const SLAB: [i32; 3] = [2, -60, 0];
const MOMENT: Duration = Duration::from_millis(400);
const RESPAWN: i32 = 0;

fn click(player: &mut Player, sequence: &mut i32) {
    *sequence += 1;
    let hit = BlockHit { pos: SLAB, direction: Direction::Up, cursor: [0.5; 3], inside: false, world_border: false };
    player.send(&play::use_item_on(&UseItemOnRequest { hand: 0, hit, sequence: *sequence }));
    player.settle(MOMENT);
}

impl Server {
    fn count_seats(&mut self, count: usize, when: &str) {
        println!("seats {when}: {count} expected");
        self.console("execute if entity @e[type=sit:entity_sit]");
        let line = self.wait_for_line("Test ", ANSWER);
        let expected = if count == 0 { "Test failed".to_owned() } else { format!("Test passed. Count: {count}") };
        assert!(line.ends_with(&expected), "{when}: {line}");
    }

    fn sits(&mut self, player: &mut Player, sequence: &mut i32, when: &str) {
        self.console(&format!("execute in minecraft:overworld run tp {} 0.5 -60 0.5 270 0", player.name));
        self.wait_for_line("Teleported", ANSWER);
        player.settle(MOMENT);
        click(player, sequence);
        self.count_seats(1, when);
        self.console(&format!("execute as {} on vehicle run data get entity @s Pos", player.name));
        self.wait_for_line("has the following entity data: [2.5d, -59.5d, 0.5d]", ANSWER);
    }
}

#[test]
fn a_seat_left_by_any_way_is_free_again() {
    if calcite_data::entity_type_id("sit:entity_sit").is_none() {
        eprintln!("skipped: this build lacks Sit");
        return;
    }
    let (mut server, dir) = start("-seats", 30700..31700, None);
    let port = server.address.port();
    let mut alex = Player::join(server.address, "Alex");
    let sequence = &mut 0;
    for command in ["setblock 2 -60 0 minecraft:oak_slab", "gamemode survival Alex", "xp add Alex 100 levels", "gamerule immediate_respawn false"] {
        server.console(command);
    }
    server.console("tp Alex 9 -60 9");
    alex.settle(MOMENT);
    alex.command("sethome base");
    alex.until_chat("Home base set");

    server.sits(&mut alex, sequence, "at first");
    for (when, command) in [
        ("after /tp", "tp Alex 20.5 -60 20.5"),
        ("after a teleport far away", "tp Alex 3000.5 -60 3000.5"),
        ("after changing dimension", "execute in minecraft:the_nether run tp Alex 8.5 100 8.5"),
        ("after /ride dismount", "ride Alex dismount"),
    ] {
        server.console(command);
        alex.settle(MOMENT);
        server.count_seats(0, when);
        server.sits(&mut alex, sequence, when);
    }
    alex.command("home base");
    alex.until_chat("Teleported to base");
    server.count_seats(0, "after /home");
    server.sits(&mut alex, sequence, "after /home");

    // The dead stay seated until they respawn, as in a boat.
    server.console("kill Alex");
    alex.settle(MOMENT);
    alex.send(&play::client_command(RESPAWN));
    alex.settle(MOMENT);
    alex.send(&play::player_loaded());
    server.count_seats(0, "after death");
    server.sits(&mut alex, sequence, "after death");

    server.console("kill Alex");
    alex.settle(MOMENT);
    drop(alex);
    std::thread::sleep(MOMENT);
    server.count_seats(0, "after logging out dead");
    let mut alex = Player::join(server.address, "Alex");
    alex.settle(MOMENT);
    alex.send(&play::client_command(RESPAWN));
    alex.settle(MOMENT);
    alex.send(&play::player_loaded());
    server.sits(&mut alex, sequence, "after logging out dead");

    // Someone else gets the slab as soon as Alex is gone.
    let mut steve = Player::join(server.address, "Steve");
    server.console("tp Alex 20.5 -60 20.5");
    alex.settle(MOMENT);
    server.sits(&mut steve, sequence, "as Steve");
    server.console("tp Steve 20.5 -60 20.5");
    steve.settle(MOMENT);

    // Logged out while seated: the seat goes and comes back with its player, and is free once left.
    server.sits(&mut alex, sequence, "before logging out");
    drop(alex);
    steve.settle(MOMENT);
    server.count_seats(0, "after logging out");
    let mut alex = Player::join(server.address, "Alex");
    alex.settle(MOMENT);
    server.count_seats(1, "after logging in");
    server.console("tp Alex 20.5 -60 20.5");
    alex.settle(MOMENT);
    server.count_seats(0, "after leaving the seat logged in on");

    server.console("summon sit:entity_sit 5.5 -59.5 5.5");
    alex.settle(MOMENT);
    server.count_seats(0, "after summoning an empty one");

    // The server stops with Alex seated.
    server.sits(&mut alex, sequence, "before the restart");
    server.stop();
    let mut server = Server::start(&dir, port);
    server.count_seats(0, "after the restart");
    let mut alex = Player::join(server.address, "Alex");
    alex.settle(MOMENT);
    server.count_seats(1, "after coming back");
    alex.send(&play::player_input(true));
    alex.settle(MOMENT);
    alex.send(&play::player_input(false));
    server.count_seats(0, "after standing up");
    server.sits(&mut alex, sequence, "after the restart");
    server.stop();
    let _ = fs::remove_dir_all(&dir);
}
