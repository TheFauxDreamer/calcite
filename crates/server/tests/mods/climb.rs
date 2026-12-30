//! Flying between the Overworld and the Aether, on a build with The Aether and Immersive Aircraft. Neither mod can do
//! this, so no Fabric server says what should happen.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use calcite_data::packets::play::{clientbound as play_out, serverbound as play_in};
use calcite_protocol::play::{self, MovePlayer, MoveVehicle, PlayerAction};
use calcite_protocol::{Reader, write_utf, write_varint};

use super::{ANSWER, Player, Server, entity_position, free_port_in, packet_id, scratch_named};

const AETHER: &str = "aether:the_aether";
const OVERWORLD: &str = "minecraft:overworld";
const CLIMB: f64 = 400.0;
const ARRIVAL: f64 = -64.0;
/// Where the Aether ends and things fall out of it.
const BOTTOM: f64 = -128.0;
const FALL: f64 = 320.0;
const TICK: Duration = Duration::from_millis(50);
/// Long enough for whatever bounces to have bounced.
const A_WHILE: Duration = Duration::from_secs(2);
/// The slots of the seats and the throttle in an aircraft's data, and the wire's name for a float.
const THROTTLE_SLOT: u8 = 18;
const FLOAT: u8 = 3;

pub fn built_in() -> bool {
    let built = ["aether:moa", "immersive_aircraft:warship"].iter().all(|kind| calcite_data::entity_type_id(kind).is_some());
    if !built {
        eprintln!("skipped: this build lacks The Aether or Immersive Aircraft");
    }
    built
}

pub fn start(name: &str, ports: std::ops::Range<u16>, config: Option<&str>) -> (Server, PathBuf) {
    let dir = scratch_named(name);
    let port = free_port_in(ports);
    fs::write(dir.join("eula.txt"), "eula=true\n").unwrap();
    fs::write(
        dir.join("server.properties"),
        format!(
            "server-ip=127.0.0.1\nserver-port={port}\nonline-mode=false\nwhite-list=false\nlevel-type=minecraft:flat\nlevel-seed=7\ngenerate-structures=false\nspawn-protection=0\nview-distance=3\nsimulation-distance=3\npause-when-empty-seconds=0\nsync-chunk-writes=false\ngamemode=creative\nallow-flight=true\n"
        ),
    )
    .unwrap();
    // Voice chat on the server's own port: a second server on its usual one stops.
    fs::create_dir_all(dir.join("config/voicechat")).unwrap();
    fs::write(dir.join("config/voicechat/voicechat-server.properties"), "port=-1\n").unwrap();
    if let Some(config) = config {
        fs::write(dir.join("config/aether-climb.toml"), config).unwrap();
    }
    (Server::start(&dir, port), dir)
}

fn payload(channel: &str, data: &[u8]) -> Vec<u8> {
    let mut packet = Vec::new();
    write_varint(&mut packet, play_in::CUSTOM_PAYLOAD);
    write_utf(&mut packet, &format!("immersive_aircraft:{channel}"), 32767).expect("short channel");
    packet.extend_from_slice(data);
    packet
}

impl Server {
    fn ask(&mut self, command: &str) -> String {
        self.console(command);
        self.wait_for_line("has the following entity data", ANSWER)
    }

    fn dimension(&mut self, who: &str) -> String {
        self.ask(&format!("data get entity {who} Dimension")).rsplit('"').nth(1).expect("a quoted name").to_owned()
    }

    pub fn position(&mut self, who: &str) -> [f64; 3] {
        entity_position(&self.ask(&format!("data get entity {who} Pos")))
    }

    fn motion(&mut self, who: &str) -> [f64; 3] {
        entity_position(&self.ask(&format!("data get entity {who} Motion")))
    }

    fn seats(&mut self, who: &str) -> Vec<String> {
        let line = self.ask(&format!("data get entity {who} SeatAssignments"));
        let list = line.split_once('{').and_then(|(_, rest)| rest.rsplit_once('}')).map_or("", |(list, _)| list);
        let mut seats: Vec<String> = list.split(", ").map(str::to_owned).collect();
        seats.sort();
        seats
    }
}

fn near(found: [f64; 3], expected: [f64; 3], by: f64) -> bool {
    found.iter().zip(expected).all(|(found, expected)| (found - expected).abs() <= by)
}

impl Player {
    fn own_id(&self) -> i32 {
        let login = self.packets.iter().find(|packet| packet_id(packet) == Some(play_out::LOGIN)).expect("the login packet is kept");
        let mut reader = Reader::new(login);
        reader.varint().expect("an id");
        reader.i32().expect("the player's id")
    }

    /// The vehicle this player was last told to sit in.
    fn vehicle(&self) -> i32 {
        let id = self.own_id();
        let vehicle = |packet: &Vec<u8>| {
            let mut reader = Reader::new(packet);
            (reader.varint().ok()? == play_out::SET_PASSENGERS).then_some(())?;
            let vehicle = reader.varint().ok()?;
            let count = reader.varint().ok()?;
            (0..count).any(|_| reader.varint().ok() == Some(id)).then_some(vehicle)
        };
        self.packets.iter().rev().find_map(vehicle).expect("the player rides something")
    }

    fn respawns(&self) -> usize {
        self.packets.iter().filter(|packet| packet_id(packet) == Some(play_out::RESPAWN)).count()
    }

    /// Moves by `step` each tick with `packet`, until the server moves the player to another dimension or `ticks` have
    /// gone by. Whether it did, and where it was then.
    pub fn fly(&mut self, mut position: [f64; 3], step: [f64; 3], ticks: usize, packet: impl Fn([f64; 3]) -> Vec<u8>) -> (bool, [f64; 3]) {
        let before = self.respawns();
        for _ in 0..ticks {
            let next = Instant::now() + TICK;
            position = [0, 1, 2].map(|axis| position[axis] + step[axis]);
            self.send(&packet(position));
            self.send(&play::client_tick_end());
            while Instant::now() < next {
                self.receive_one();
                if self.respawns() > before {
                    self.send(&play::player_loaded());
                    self.settle(Duration::from_millis(500));
                    return (true, position);
                }
            }
        }
        (false, position)
    }

    /// What an aircraft's data told this player from packet `since` on, one packet each.
    fn told_of(&self, vehicle: i32, since: usize) -> Vec<&[u8]> {
        let about = |packet: &&Vec<u8>| {
            let mut reader = Reader::new(packet);
            reader.varint().ok() == Some(play_out::SET_ENTITY_DATA) && reader.varint().ok() == Some(vehicle)
        };
        self.packets[since..].iter().filter(about).map(Vec::as_slice).collect()
    }

    /// Whether the first word this player got of an aircraft came with its throttle.
    fn announced_running(&self, vehicle: i32, throttle: f32) -> bool {
        let added = |packet: &Vec<u8>| {
            let mut reader = Reader::new(packet);
            reader.varint().ok() == Some(play_out::ADD_ENTITY) && reader.varint().ok() == Some(vehicle)
        };
        let told = self.packets.iter().position(added).and_then(|added| self.packets.get(added + 1));
        told.is_some_and(|told| packet_id(told) == Some(play_out::SET_ENTITY_DATA) && tells_throttle(told, throttle))
    }

    /// The aircraft this player flew into another dimension had its throttle from the first this player heard of it,
    /// and kept it.
    fn kept_throttle(&self, since: usize, throttle: f32) -> bool {
        let told = self.told_of(self.vehicle(), since);
        told.first().is_some_and(|first| tells_throttle(first, throttle)) && !told.iter().any(|packet| tells_throttle(packet, 0.0))
    }
}

fn tells_throttle(packet: &[u8], throttle: f32) -> bool {
    let mut told = vec![THROTTLE_SLOT, FLOAT];
    told.extend_from_slice(&throttle.to_be_bytes());
    packet.windows(told.len()).any(|window| window == told)
}

pub fn steer(position: [f64; 3]) -> Vec<u8> {
    play::move_vehicle(&MoveVehicle { position, rotation: [30.0, 0.0], on_ground: false })
}

fn glide(position: [f64; 3]) -> Vec<u8> {
    play::move_player(&MovePlayer { position: Some(position), rotation: Some([30.0, -20.0]), on_ground: false, horizontal_collision: false })
}

/// Puts players into a new aircraft high up, the first of them in the pilot's seat.
pub fn board(server: &mut Server, kind: &str, players: &mut [&mut Player], [x, y, z]: [f64; 3]) {
    for player in players.iter_mut() {
        server.console(&format!("execute in {OVERWORLD} run tp {} {x} {y} {z}", player.name));
        server.wait_for_line("Teleported", ANSWER);
        player.settle(Duration::from_millis(400));
    }
    server.console(&format!("execute in {OVERWORLD} run summon immersive_aircraft:{kind} {x} {y} {z} {{Tags:[\"flown\"],Rotation:[30f,0f]}}"));
    for player in players.iter() {
        server.console(&format!("ride {} mount @e[tag=flown,limit=1]", player.name));
        server.wait_for_line("started riding", ANSWER);
    }
    for player in players {
        player.settle(Duration::from_millis(200));
    }
}

pub const FLOWN: &str = "@e[tag=flown,limit=1]";

#[test]
fn aircraft_and_gliders_fly_into_the_aether_and_back() {
    if !built_in() {
        return;
    }
    let (mut server, dir) = start("-climb", 27700..28700, None);
    assert!(fs::read_to_string(dir.join("config/aether-climb.toml")).expect("the settings were written").contains("climb_height = 400"));
    let mut alex = Player::join(server.address, "Alex");
    let mut steve = Player::join(server.address, "Steve");
    // Someone who is in the Aether already, where the others will arrive.
    let mut nora = Player::join(server.address, "Nora");
    server.console(&format!("execute in {AETHER} run tp Nora 8.5 90 8.5"));
    server.wait_for_line("Teleported", ANSWER);
    nora.settle(A_WHILE);

    // Two in a warship, Steve in its third seat, where he would not sit if they boarded again.
    board(&mut server, "warship", &mut [&mut alex, &mut steve], [8.5, 394.0, 8.5]);
    let mut seat = Vec::new();
    write_varint(&mut seat, steve.vehicle());
    write_varint(&mut seat, 2);
    steve.send(&payload("change_seat", &seat));
    alex.send(&payload("engine_power", &0.73f32.to_be_bytes()));
    steve.settle(Duration::from_millis(300));
    alex.settle(Duration::from_millis(300));
    assert!(alex.told_of(alex.vehicle(), 0).iter().any(|packet| tells_throttle(packet, 0.73)), "the throttle is set");
    let seats = server.seats(FLOWN);
    assert!(seats.len() == 2 && seats[0].ends_with(": 0") != seats[1].ends_with(": 0") && seats.iter().any(|seat| seat.ends_with(": 2")), "{seats:?}");

    let (before, others, step) = (alex.packets.len(), steve.packets.len(), [0.2, 0.25, 0.1]);
    let start = server.position(FLOWN);
    let (crossed, left) = alex.fly(start, step, 60, steer);
    assert!(crossed && left[1] >= CLIMB && left[1] < CLIMB + 2.0, "they went at {left:?}");
    steve.settle(Duration::from_millis(300));
    assert_eq!([server.dimension("Alex"), server.dimension("Steve")], [AETHER, AETHER]);
    let arrived = server.position(FLOWN);
    assert!((ARRIVAL..ARRIVAL + 5.0).contains(&arrived[1]) && (arrived[0] - left[0]).abs() < 1.0 && (arrived[2] - left[2]).abs() < 1.0, "they left at {left:?} and arrived at {arrived:?}");
    let motion = server.motion(FLOWN);
    assert!(near(motion, step, 0.02), "they fly on with {motion:?}");
    assert_eq!(server.seats(FLOWN), seats, "everyone keeps their seat");
    // Long enough for the server to turn it off again, if anything there does.
    alex.settle(A_WHILE);
    steve.settle(Duration::from_millis(200));
    assert!(alex.kept_throttle(before, 0.73), "the pilot's engine keeps its throttle");
    assert!(steve.kept_throttle(others, 0.73), "and so it does for whoever flies along");
    nora.settle(Duration::from_millis(200));
    assert!(nora.announced_running(alex.vehicle(), 0.73), "whoever is there sees it arrive with its engine on");

    // Down again. The way back up starts well above where it comes out, so it stays there.
    let (before, others) = (alex.packets.len(), steve.packets.len());
    let down = [0.1, -1.5, 0.2];
    let (crossed, left) = alex.fly(arrived, down, 200, steer);
    assert!(crossed && left[1] <= BOTTOM && left[1] > BOTTOM - 5.0, "they fell out at {left:?}");
    steve.settle(A_WHILE);
    alex.settle(Duration::from_millis(200));
    assert_eq!([server.dimension("Alex"), server.dimension("Steve")], [OVERWORLD, OVERWORLD]);
    let arrived = server.position(FLOWN);
    assert!(arrived[1] < FALL && arrived[1] > FALL - 10.0, "they arrived at {arrived:?}");
    let motion = server.motion(FLOWN);
    assert!(near(motion, down, 0.05), "they fall on with {motion:?}");
    assert_eq!(server.seats(FLOWN), seats, "everyone keeps their seat on the way down");
    assert!(alex.kept_throttle(before, 0.73) && steve.kept_throttle(others, 0.73), "the engine keeps its throttle on the way down");

    // An island where they would come out: they arrive above it, clear of it by what an aircraft may sink.
    server.console(&format!("execute in {AETHER} run forceload add -16 -16 31 31"));
    server.wait_for_line("force loaded", ANSWER);
    server.console(&format!("execute in {AETHER} run fill -8 -83 -8 28 -67 28 minecraft:stone"));
    server.wait_for_line("Successfully filled", ANSWER);
    server.console(&format!("execute in {OVERWORLD} run tp {FLOWN} 8.5 398 8.5 30 0"));
    server.wait_for_line("Teleported", ANSWER);
    alex.settle(Duration::from_millis(400));
    let (crossed, _) = alex.fly([8.5, 398.0, 8.5], [0.0, 0.5, 0.0], 20, steer);
    assert!(crossed, "they went up again");
    steve.settle(Duration::from_millis(300));
    let arrived = server.position(FLOWN);
    assert!((-66.0 + 24.0..0.0).contains(&arrived[1]), "they arrived at {arrived:?}, over an island up to -67");
    assert_eq!(server.dimension("Steve"), AETHER);
    server.console("kill @e[tag=flown]");
    server.wait_for_line("Killed", ANSWER);

    // An empty aircraft stays in the Overworld, however high it is.
    server.console("tp Steve 8.5 -60 8.5");
    server.console(&format!("execute in {OVERWORLD} run tp Alex 8.5 405 8.5"));
    alex.settle(Duration::from_millis(400));
    server.console(&format!("execute in {OVERWORLD} run summon immersive_aircraft:airship 8.5 410 8.5 {{Tags:[\"flown\"]}}"));
    alex.settle(Duration::from_millis(400));
    server.console(&format!("execute in {OVERWORLD} if entity @e[tag=flown,distance=0..] run say it stayed"));
    server.wait_for_line("it stayed", ANSWER);
    assert_eq!(server.dimension("Alex"), OVERWORLD, "nobody on foot goes either");
    server.console("kill @e[tag=flown]");

    // On an elytra.
    server.console("item replace entity Alex armor.chest with minecraft:elytra");
    server.wait_for_line("Replaced 1 slot", ANSWER);
    server.console(&format!("execute in {OVERWORLD} run tp Alex 100.5 394 8.5"));
    alex.until("the teleport", |packet| packet_id(packet) == Some(play_out::PLAYER_POSITION));
    alex.settle(Duration::from_millis(400));
    alex.send(&glide([100.5, 393.9, 8.5]));
    alex.send(&play::player_command(alex.own_id(), PlayerAction::StartFallFlying));
    alex.send(&play::client_tick_end());
    let step = [0.3, 0.6, 0.2];
    let (crossed, left) = alex.fly([100.5, 393.9, 8.5], step, 40, glide);
    assert!(crossed && left[1] >= CLIMB, "the glider went at {left:?}");
    assert_eq!(server.dimension("Alex"), AETHER);
    assert!(server.ask("data get entity Alex FallFlying").ends_with("1b"), "still gliding");
    let arrived = server.position("Alex");
    assert!((ARRIVAL..ARRIVAL + 10.0).contains(&arrived[1]) && (arrived[0] - left[0]).abs() < 1.0, "the glider left at {left:?} and arrived at {arrived:?}");
    let told = alex.position.as_ref().expect("a position");
    assert!((told.yaw - 30.0).abs() < 0.01 && (told.pitch + 20.0).abs() < 0.01, "facing {} {}", told.yaw, told.pitch);
    let (crossed, left) = alex.fly(arrived, [0.3, -1.5, 0.2], 200, glide);
    assert!(crossed && left[1] <= BOTTOM, "the glider fell out at {left:?}");
    alex.settle(A_WHILE);
    assert_eq!(server.dimension("Alex"), OVERWORLD);
    assert!(server.position("Alex")[1] < FALL);
    server.stop();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_climb_can_be_switched_off() {
    if !built_in() {
        return;
    }
    let (mut server, dir) = start("-climb-off", 28700..29700, Some("enabled = false\n"));
    let mut alex = Player::join(server.address, "Alex");
    board(&mut server, "biplane", &mut [&mut alex], [8.5, 396.0, 8.5]);
    let (crossed, position) = alex.fly([8.5, 396.0, 8.5], [0.0, 0.5, 0.0], 20, steer);
    assert!(!crossed && position[1] > CLIMB);
    assert_eq!(server.dimension("Alex"), OVERWORLD);
    server.stop();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn heights_that_would_bounce_are_not_used() {
    if !built_in() {
        return;
    }
    let (mut server, dir) = start("-climb-heights", 29700..30700, Some("climb_height = 300\narrival_height = 90\n"));
    let mut alex = Player::join(server.address, "Alex");
    board(&mut server, "gyrodyne", &mut [&mut alex], [8.5, 330.0, 8.5]);
    let (crossed, position) = alex.fly([8.5, 330.0, 8.5], [0.0, 1.0, 0.0], 60, steer);
    assert!(!crossed && position[1] > 389.0, "300 is too low to climb at");
    let (crossed, left) = alex.fly(position, [0.0, 1.0, 0.0], 20, steer);
    assert!(crossed && left[1] >= CLIMB);
    assert!(server.position(FLOWN)[1] >= 90.0, "the arrival height is the one set");
    server.stop();
    let _ = fs::remove_dir_all(&dir);
}
