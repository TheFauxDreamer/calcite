//! Immersive Aircraft against the modpack's Fabric server (see `fabric.rs`): placing, boarding and changing seats,
//! steering, empty flight, fuel, damage, the menu, weapons, crafting and the mod's settings.
//! The Fabric jar is a private build for 26.4.1.

use std::net::SocketAddr;
use std::time::Duration;

use calcite_data::packets::play::serverbound;
use calcite_data::registry;
use calcite_protocol::play::{self, MoveVehicle, UseItemRequest};
use calcite_protocol::{PacketWriter, Reader, write_utf, write_varint};

use super::boats::use_on;
use super::commands::{ASKER, run, step_ticks};
use super::join::Session;
use super::party::{Party, compare_parties};
use super::players::OPERATOR;
use super::scenario::{Script, compare_scattered_scenarios};
use super::sight::punch;
use super::waits::STEP;

pub const GROUP: &str = "aircraft-place";
pub const BREAK_GROUP: &str = "aircraft-break";
pub const SEATS_GROUP: &str = "aircraft-seats";
pub const STEER_GROUP: &str = "aircraft-steer";

pub const CONFIG: &str = "config/immersive_aircraft.json";

const NAMESPACE: &str = "immersive_aircraft";
const ENTITY_TYPES: &str = "minecraft:entity_type";
pub const SETTLE: Duration = Duration::from_millis(1000);
pub const KINDS: [&str; 7] = ["airship", "cargo_airship", "warship", "biplane", "gyrodyne", "quadrocopter", "bamboo_hopper"];

const FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule advance_time false",
    "gamerule spawn_mobs false",
    "gamemode survival",
    "tp @s 0.5 -60 0.5 270 0",
    "clear",
    "tick freeze",
];
pub const END: &[&str] = &["kill @e[type=!player]", "kill @e[type=item]", "clear", "gamemode survival", "tick unfreeze"];
pub const FLIGHT: &[&str] = &["Pos", "Motion", "Rotation", "OnGround", "fall_distance"];
pub const STATE: &[&str] = &["VehicleHealth", "Color", "Inventory", "SeatAssignments", "CustomName", "Fuel0", "Fuel1", "Fuel2"];

// What the mod sends in an order of its own.

/// Whether this is a slot of an aircraft that ticks in real time: it tells one slot each tick, so when depends on the
/// clock.
pub fn told_in_passing(channel: &str, data: &[u8], flown: &[i32]) -> bool {
    channel == "immersive_aircraft:inventory_update" && Reader::new(data).i32().is_ok_and(|id| flown.contains(&id))
}

/// The two messages that describe the aircraft, whose upgrades and mount types come out of maps by identity: shown with
/// those sorted. `None` for any other channel.
pub fn shown(channel: &str, data: &[u8]) -> Option<String> {
    let mut reader = Reader::new(data);
    let lines = match channel.strip_prefix(NAMESPACE)? {
        ":vehicle_upgrades" => {
            let mut upgrades: Vec<String> = (0..reader.i32().ok()?).map(|_| Some(format!("{} {}", reader.utf(32767).ok()?, stats(&mut reader)?))).collect::<Option<_>>()?;
            upgrades.sort();
            upgrades
        }
        ":aircraft_data" => (0..reader.i32().ok()?).map(|_| vehicle(&mut reader)).collect::<Option<_>>()?,
        _ => return None,
    };
    Some(format!("{channel} {} left over\n    {}", reader.rest().len(), lines.join("\n    ")))
}

fn stats(reader: &mut Reader) -> Option<String> {
    let stats: Vec<String> = (0..reader.i32().ok()?).map(|_| Some(format!("{}={}", reader.utf(32767).ok()?, reader.f32().ok()?))).collect::<Option<_>>()?;
    Some(stats.join(","))
}

fn floats(reader: &mut Reader, count: usize) -> Option<String> {
    let floats: Vec<String> = (0..count).map(|_| Some(reader.f32().ok()?.to_string())).collect::<Option<_>>()?;
    Some(floats.join(" "))
}

fn ints(reader: &mut Reader, count: usize) -> Option<String> {
    let ints: Vec<String> = (0..count).map(|_| Some(reader.i32().ok()?.to_string())).collect::<Option<_>>()?;
    Some(ints.join(" "))
}

fn listed(reader: &mut Reader, one: impl Fn(&mut Reader) -> Option<String>) -> Option<String> {
    let entries: Vec<String> = (0..reader.i32().ok()?).map(|_| one(reader)).collect::<Option<_>>()?;
    Some(format!("[{}]", entries.join("; ")))
}

fn slot(reader: &mut Reader) -> Option<String> {
    let kind = reader.utf(32767).ok()?;
    let place = ints(reader, 3)?;
    let rest = match kind.as_str() {
        "ingredient" => format!("{} {}", reader.utf(32767).ok()?, reader.i32().ok()?),
        "weapon" | "booster" | "banner" | "dye" => reader.i32().ok()?.to_string(),
        _ => String::new(),
    };
    Some(format!("{kind} {place} {rest}"))
}

fn mounts(reader: &mut Reader) -> Option<String> {
    let slot = reader.i32().ok()?;
    let mut kinds: Vec<String> = (0..reader.i32().ok()?)
        .map(|_| Some(format!("{}: {}", reader.i32().ok()?, listed(reader, |reader| Some(format!("{} {}", floats(reader, 16)?, reader.bool().ok()?)))?)))
        .collect::<Option<_>>()?;
    kinds.sort();
    Some(format!("slot {slot} {kinds:?}"))
}

fn vehicle(reader: &mut Reader) -> Option<String> {
    let name = reader.utf(32767).ok()?;
    let seat = |reader: &mut Reader| Some(format!("{} {} {}", floats(reader, 6)?, reader.varint().ok()?, floats(reader, 3)?));
    Some(format!(
        "{name} stats {} slots {} boxed {} mounts {} seats {} shapes {} trails {}",
        stats(reader)?,
        listed(reader, slot)?,
        listed(reader, |reader| ints(reader, 4))?,
        listed(reader, mounts)?,
        listed(reader, |reader| listed(reader, seat))?,
        listed(reader, |reader| floats(reader, 5))?,
        listed(reader, |reader| Some(format!("{} {}", floats(reader, 6)?, reader.i32().ok()?)))?,
    ))
}

/// The mod's settings with each table's entries sorted. Its defaults are `Map.of`, whose order is another each time the
/// server starts.
pub fn settings_shown(text: &str) -> String {
    let mut shown = Vec::new();
    let mut entries = Vec::new();
    for line in text.lines() {
        if line.starts_with("    ") {
            entries.push(line.trim_end_matches(',').to_owned());
            continue;
        }
        entries.sort();
        shown.append(&mut entries);
        shown.push(line.to_owned());
    }
    shown.join("\n")
}

// What the mod's client sends.

pub fn payload(channel: &str, data: &[u8]) -> Vec<u8> {
    let mut packet = Vec::new();
    write_varint(&mut packet, serverbound::CUSTOM_PAYLOAD);
    write_utf(&mut packet, &format!("{NAMESPACE}:{channel}"), 32767).expect("short channel");
    packet.extend_from_slice(data);
    packet
}

const DISMOUNT: i32 = 0;
const BOOST: i32 = 2;
const DAMAGE: i32 = 3;

fn pick(entity: i32) -> Vec<u8> {
    PacketWriter::new(serverbound::PICK_ITEM_FROM_ENTITY).varint(entity).bool(true).finish()
}

pub fn command(key: i32, velocity: [f64; 3]) -> Vec<u8> {
    let mut data = key.to_be_bytes().to_vec();
    velocity.iter().for_each(|axis| data.extend(axis.to_be_bytes()));
    payload("command", &data)
}

fn collision(damage: f32) -> Vec<u8> {
    payload("collision", &damage.to_be_bytes())
}

fn engine_power(power: f32) -> Vec<u8> {
    payload("engine_power", &power.to_be_bytes())
}

pub fn pilot_input(vehicle: i32, input: [f32; 3]) -> Vec<u8> {
    let mut data = Vec::new();
    write_varint(&mut data, vehicle);
    input.iter().for_each(|axis| data.extend(axis.to_be_bytes()));
    payload("pilot_input", &data)
}

pub fn change_seat(vehicle: i32, seat: i32) -> Vec<u8> {
    let mut data = Vec::new();
    write_varint(&mut data, vehicle);
    write_varint(&mut data, seat);
    payload("change_seat", &data)
}

fn request_inventory(vehicle: i32) -> Vec<u8> {
    payload("inventory", &vehicle.to_be_bytes())
}

// Setting up and looking.

fn type_id(kind: &str) -> i32 {
    registry(ENTITY_TYPES).and_then(|types| types.id_of(&format!("{NAMESPACE}:{kind}"))).expect("the mod has the type") as i32
}

fn last_spawned(session: &Session, kind: &str) -> i32 {
    let kind = type_id(kind);
    session.transcript.spawned.iter().rev().find(|(_, spawned)| *spawned == kind).map(|(id, _)| *id).expect("the aircraft came")
}

/// Summons an aircraft tagged `ship`.
pub fn summon(session: &mut Session, kind: &str, at: &str, rest: &str) -> i32 {
    let uuid = session.transcript.spawned.len();
    run(session, &[&format!(r#"summon {NAMESPACE}:{kind} {at} {{Tags:["ship"],UUID:[I;7,7,7,{uuid}]{rest}}}"#)]);
    last_spawned(session, kind)
}

pub fn look(session: &mut Session, keys: &[&str]) {
    for key in keys {
        run(session, &[&format!("data get entity @e[tag=ship,limit=1] {key}")]);
    }
}

/// An aircraft's moves, and those of its riders, go out every few ticks, counted from when it came: the steps look at where it is instead.
fn hide_moves(session: &mut Session) {
    let cow = registry(ENTITY_TYPES).and_then(|types| types.id_of("minecraft:cow")).expect("vanilla has cows") as i32;
    session.transcript.hidden_mover_kinds = KINDS.map(type_id).into_iter().chain([cow]).collect();
}

pub fn start(session: &mut Session) {
    hide_moves(session);
    session.transcript.confirm_teleports = true;
    run(session, FIELD);
}

fn aim(sequence: i32, pitch: f32) -> Vec<u8> {
    play::use_item(&UseItemRequest { hand: 0, sequence, yaw: 270.0, pitch })
}

// Placing.

const CARGO: &str = r#"[custom_name={text:"Bess",color:"aqua"},dyed_color=1193046,container=[{slot:0,item:{id:"minecraft:coal",count:12}},{slot:4,item:{id:"minecraft:dirt",count:3}},{slot:200,item:{id:"minecraft:stone"}}]]"#;

fn placing(session: &mut Session) {
    start(session);
    let mut sequence = 0;
    let mut place = |session: &mut Session, label: &str, pitch: f32| {
        sequence += 1;
        session.step(label, &[aim(sequence, pitch)], SETTLE);
    };
    run(session, &["scoreboard objectives add placed minecraft.used:immersive_aircraft.biplane"]);
    for kind in KINDS {
        run(session, &[&format!("item replace entity @s weapon.mainhand with {NAMESPACE}:{kind} 2")]);
        place(session, "uses it at the sky", -60.0);
        place(session, "uses it too close", 80.0);
        place(session, "places it", 22.5);
        run(session, &[&format!("tag @e[type={NAMESPACE}:{kind}] add ship")]);
        look(session, FLIGHT);
        look(session, STATE);
        place(session, "places it inside the other", 22.5);
        run(session, &["kill @e[tag=ship]", &format!("item replace entity @s weapon.mainhand with {NAMESPACE}:{kind}{CARGO}")]);
        place(session, "places one with cargo", 22.5);
        run(session, &[&format!("tag @e[type={NAMESPACE}:{kind}] add ship")]);
        look(session, STATE);
        let ship = last_spawned(session, kind);
        session.step("picks it", &[pick(ship)], STEP);
        run(session, &["gamemode creative"]);
        session.step("picks it in creative", &[pick(ship)], STEP);
        run(session, &["gamemode survival", "kill @e[type=!player]", "clear"]);
    }
    run(session, &["scoreboard players get @s placed", "scoreboard objectives remove placed"]);
    run(session, &["fill 3 -61 -2 6 -61 2 minecraft:water", &format!("item replace entity @s weapon.mainhand with {NAMESPACE}:biplane 3")]);
    place(session, "places one on water", 22.5);
    run(session, &["kill @e[type=!player]", "setblock 5 -60 1 minecraft:oak_fence"]);
    place(session, "places one against a fence", 22.5);
    run(session, &["setblock 5 -60 1 minecraft:air", "fill 3 -61 -2 6 -61 2 minecraft:grass_block", "gamemode creative"]);
    place(session, "places one in creative", 22.5);
    run(session, END);
}

/// Every way an aircraft goes away, with what it leaves.
fn breaking(session: &mut Session) {
    start(session);
    let hold = r#",Color:255,Inventory:[{Slot:0b,id:"minecraft:coal",count:4},{Slot:3b,id:"immersive_aircraft:sturdy_pipes",count:1},{Slot:12b,id:"minecraft:stone",count:7}]"#;
    for kind in KINDS {
        let ship = summon(session, kind, "4.5 -60 0.5", hold);
        for hit in 0..7 {
            session.step(&format!("punches the {kind} ({hit})"), &[play::attack(ship), punch()], SETTLE);
        }
        run(session, &[r#"execute as @e[type=item] run data get entity @s Item"#, "kill @e[type=!player]", "gamemode creative"]);
        let ship = summon(session, kind, "4.5 -60 0.5", hold);
        session.step(&format!("breaks a {kind} in creative"), &[play::attack(ship), punch()], SETTLE);
        run(session, &[r#"execute as @e[type=item] run data get entity @s Item"#, "kill @e[type=!player]", "gamemode survival"]);
    }
    run(session, END);
}

pub fn compare(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((fabric, None), (ours, None), GROUP, &[(OPERATOR, placing)])
}

pub fn compare_breaking(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scattered_scenarios((fabric, None), (ours, None), BREAK_GROUP, &[(OPERATOR, breaking)])
}

// Seats.

const CROWD: &[&str] = &[
    "op Asker",
    "gamerule locator_bar false",
    "gamerule random_tick_speed 0",
    "gamerule spawn_mobs false",
    "gamemode survival @a",
    "tp Operator 0.5 -60 0.5 270 0",
    "tp Asker 0.5 -60 2.5 270 0",
    "tick freeze",
];

struct Crew<'a, 'b> {
    party: &'a mut Party<'b>,
    ship: i32,
}

impl Crew<'_, '_> {
    fn run(&mut self, commands: &[&str]) {
        for command in commands {
            self.party.step(OPERATOR, &format!("/{command}"), &[play::chat_command(command)]);
        }
    }

    fn summon(&mut self, kind: &str, rest: &str) {
        let uuid = self.party.session(OPERATOR).transcript.spawned.len();
        self.run(&[&format!(r#"summon {NAMESPACE}:{kind} 5.5 -60 1.5 {{Tags:["ship"],UUID:[I;7,7,7,{uuid}]{rest}}}"#)]);
        self.ship = last_spawned(self.party.session(OPERATOR), kind);
        // With a player aboard an aircraft ticks on while everything else is frozen.
        for name in [OPERATOR, ASKER] {
            self.party.session(name).transcript.flown.push(self.ship);
        }
    }

    fn act(&mut self, name: &str, label: &str, packet: Vec<u8>) {
        self.party.step(name, label, &[packet]);
    }

    fn board(&mut self, name: &str) {
        let packet = use_on(self.ship, false);
        self.act(name, "gets aboard", packet);
    }

    fn sneak_use(&mut self, name: &str) {
        self.act(name, "sneaks", play::player_input(true));
        let packet = use_on(self.ship, true);
        self.act(name, "uses it sneaking", packet);
        self.act(name, "stops sneaking", play::player_input(false));
    }

    fn seat(&mut self, name: &str, seat: i32) {
        let packet = change_seat(self.ship, seat);
        self.act(name, &format!("changes to seat {seat}"), packet);
    }

    fn off(&mut self, name: &str) {
        self.act(name, "gets off", command(DISMOUNT, [0.0; 3]));
    }

    fn look(&mut self) {
        self.run(&["data get entity @e[tag=ship,limit=1] SeatAssignments", "data get entity Operator Pos", "data get entity Asker Pos"]);
    }

    fn clear(&mut self) {
        self.run(&["kill @e[type=!player]", "tp Operator 0.5 -60 0.5 270 0", "tp Asker 0.5 -60 2.5 270 0"]);
    }
}

fn seats(party: &mut Party) {
    party.join(OPERATOR);
    party.join(ASKER);
    for name in [OPERATOR, ASKER] {
        party.confirm_teleports(name);
        // Riders turn and move with an aircraft that ticks in real time.
        let session = party.session(name);
        hide_moves(session);
        let player = registry(ENTITY_TYPES).and_then(|types| types.id_of("minecraft:player")).expect("vanilla has players") as i32;
        let players: Vec<i32> = session.transcript.spawned.iter().filter(|(_, kind)| *kind == player).map(|(id, _)| *id).collect();
        session.transcript.hidden_movers.extend(players);
    }
    let mut crew = Crew { party, ship: 0 };
    crew.run(CROWD);
    for kind in KINDS {
        crew.summon(kind, "");
        crew.board(OPERATOR);
        crew.board(ASKER);
        crew.look();
        crew.act(ASKER, "sneaks aboard", play::player_input(true));
        crew.act(ASKER, "stands up aboard", play::player_input(false));
        for seat in [1, 0, 0, 3, 7, -1] {
            crew.seat(OPERATOR, seat);
        }
        crew.look();
        crew.seat(ASKER, 0);
        crew.look();
        crew.off(OPERATOR);
        crew.sneak_use(OPERATOR);
        crew.look();
        crew.off(ASKER);
        crew.sneak_use(OPERATOR);
        crew.act(OPERATOR, "closes the menu", play::container_close(1));
        crew.clear();
    }
    // A passenger who logs out frees the seat; the pilot flies on.
    crew.summon("warship", "");
    crew.board(OPERATOR);
    crew.board(ASKER);
    crew.look();
    crew.party.leave(ASKER);
    crew.run(&["data get entity @e[tag=ship,limit=1] SeatAssignments", "execute as @e[tag=ship] on passengers run say aboard"]);
    crew.off(OPERATOR);
    crew.run(&["kill @e[type=!player]"]);
    crew.run(END);
}

const COW: &str = r#"summon cow 5.5 -60 1.5 {NoAI:1b,Silent:1b,Tags:["mate"],Rotation:[30f,10f],UUID:[I;7,3,1,1]}"#;
const HERD_LOOKS: &[&str] = &["data get entity @e[tag=mate,limit=1] Pos", "data get entity @e[tag=mate,limit=1] Rotation", "execute as @e[tag=ship] on passengers run say aboard", "execute as @e[tag=ship] on controller run say flies"];

/// Creatures in the seats, by command, by touch, and as the pilot.
fn creatures(session: &mut Session) {
    start(session);
    for kind in KINDS {
        let ship = summon(session, kind, "5.5 -60 1.5", ",Rotation:[45f,0f]");
        run(session, &[COW, "ride @e[tag=mate,limit=1] mount @e[tag=ship,limit=1]"]);
        look(session, &["SeatAssignments"]);
        run(session, HERD_LOOKS);
        step_ticks(session, 2);
        run(session, HERD_LOOKS);
        session.transcript.flown.push(ship);
        session.step("gets aboard with it", &[use_on(ship, false)], SETTLE);
        look(session, &["SeatAssignments"]);
        run(session, &["ride @s dismount", "ride @e[tag=mate,limit=1] dismount"]);
        run(session, &["data get entity @e[tag=mate,limit=1] Pos", "kill @e[type=!player]", "tp @s 0.5 -60 0.5 270 0"]);
    }
    for boarder in ["pig", "zombie", "squid", "armor_stand", "iron_golem", "chicken"] {
        summon(session, "cargo_airship", "5.5 -60 1.5", "");
        run(session, &[&format!(r#"summon {boarder} 5.5 -60 3.0 {{NoAI:1b,Silent:1b,Tags:["mate"],Rotation:[0f,0f],UUID:[I;7,3,1,2]}}"#), "tp @e[tag=mate] 5.5 -60 2.4"]);
        step_ticks(session, 2);
        look(session, &["SeatAssignments"]);
        run(session, &["execute as @e[tag=ship] on passengers run say aboard", "kill @e[type=!player]"]);
    }
    run(session, END);
}

pub fn compare_seats(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    let mut failures = compare_parties((fabric, None), (ours, None), SEATS_GROUP, seats);
    failures.extend(compare_scattered_scenarios((fabric, None), (ours, None), SEATS_GROUP, &[(OPERATOR, creatures)]));
    failures
}

// Steering.

const BOOST_DATA: u8 = 16;
const DRIVE: [[f64; 3]; 3] = [[4.6, -60.0, 0.6], [4.9, -59.8, 0.8], [5.3, -59.5, 1.0]];
const FUELLED: &str = r#",Fuel0:5000,Fuel1:5000,Fuel2:5000,Inventory:[{Slot:0b,id:"minecraft:firework_rocket",count:2,components:{"minecraft:fireworks":{flight_duration:3b}}},{Slot:1b,id:"minecraft:firework_rocket",count:2},{Slot:9b,id:"minecraft:firework_rocket",count:1}]"#;

fn drive(position: [f64; 3]) -> Vec<u8> {
    play::move_vehicle(&MoveVehicle { position, rotation: [280.0, 5.0], on_ground: false })
}

fn steering(session: &mut Session) {
    start(session);
    for kind in KINDS {
        let ship = summon(session, kind, "4.5 -60 0.5", FUELLED);
        if kind == "gyrodyne" {
            // Pedalling tires its pilot each tick.
            run(session, &["gamemode creative"]);
        }
        let step = |session: &mut Session, label: &str, packet: Vec<u8>| session.step(&format!("{kind}: {label}"), &[packet], SETTLE);
        step(session, "throttle before boarding", engine_power(1.0));
        step(session, "asks for what is in it", request_inventory(ship));
        session.transcript.flown.push(ship);
        step(session, "gets aboard", use_on(ship, false));
        step(session, "full throttle", engine_power(1.0));
        step(session, "pushes the stick", pilot_input(ship, [0.5, 1.0, -7.0]));
        step(session, "another aircraft's stick", pilot_input(ship + 1, [1.0, 1.0, 1.0]));
        step(session, "a stick that is not a number", pilot_input(ship, [f32::NAN, 1.0, 1.0]));
        for spot in DRIVE {
            step(session, "flies", drive(spot));
        }
        // What is left of a boost counts down each tick.
        session.transcript.dropped_data.push(BOOST_DATA);
        step(session, "boosts", command(BOOST, [0.0; 3]));
        step(session, "boosts again", command(BOOST, [0.0; 3]));
        look(session, &["Inventory", "SeatAssignments"]);
        step(session, "sneaks", play::player_input(true));
        step(session, "stops sneaking", play::player_input(false));
        step(session, "half throttle", engine_power(0.5));
        step(session, "a command that does nothing", command(DAMAGE, [0.0; 3]));
        step(session, "digs", play::player_action(&dig()));
        step(session, "stops digging", play::player_action(&play::ActionRequest { action: play::ItemAction::AbortDestroyBlock, ..dig() }));
        step(session, "jumps off", command(DISMOUNT, [0.1, 0.2, 0.3]));
        step(session, "throttle from the ground", engine_power(1.0));
        run(session, &["data get entity @s Pos", "kill @e[type=!player]", "tp @s 0.5 -60 0.5 270 0", "gamemode survival"]);
        session.transcript.dropped_data.clear();
    }
    run(session, END);
}

fn dig() -> play::ActionRequest {
    play::ActionRequest { action: play::ItemAction::StartDestroyBlock, position: play::pack_position([3, -61, 0]), direction: 1, sequence: 1 }
}

/// Hitting things as the pilot, whose client says how hard.
fn colliding(session: &mut Session) {
    start(session);
    for damage in [0.05, 0.4, 0.4, 30.0] {
        let ship = summon(session, "airship", "4.5 -60 0.5", "");
        session.transcript.flown.push(ship);
        session.step("collides from the ground", &[collision(damage)], STEP);
        session.step("gets aboard", &[use_on(ship, false)], SETTLE);
        session.step("collides", &[collision(damage)], SETTLE);
        look(session, &["VehicleHealth"]);
        run(session, &["data get entity @s Health", "kill @e[type=!player]", "effect give @s instant_health 1 9", "tp @s 0.5 -60 0.5 270 0"]);
    }
    run(session, END);
}

pub fn compare_steering(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    let scenes: &[(&str, Script)] = &[(OPERATOR, steering), (OPERATOR, colliding)];
    compare_scattered_scenarios((fabric, None), (ours, None), STEER_GROUP, scenes)
}

