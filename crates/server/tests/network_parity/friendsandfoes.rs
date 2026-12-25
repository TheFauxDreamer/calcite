//! Friends & Foes against the modpack's Fabric server (see `fabric.rs`).
//!
//! `friendsandfoes-blocks`: the blocks with code of their own. Crab eggs placed on their burrow blocks and elsewhere,
//! stacked, and broken by a player; a penguin egg cracking on its scheduled ticks, far off; copper buttons pressed,
//! waxed with honeycomb in either hand, unwaxed and scraped with an axe.
//!
//! `friendsandfoes-world`: where F&F's structures and the Beekeeper Hut generate, as `/locate` finds them, and the
//! villages whose house pools F&F adds its beekeeper areas to. Every structure start the searches save is compared,
//! pieces and all. The citadel is left out: on Fabric, `/locate` for it throws (see `CitadelStructure` in the
//! modded-content notes).
//!
//! `friendsandfoes-mooblooms`: the moobloom. Its variant as spawned, from the data, and from a flower fed to it; stew,
//! milk and feeding; shears, which turn it into a cow and drop its flowers; a spawn egg; the flowers adults plant over
//! a long stretch of ticks; and a bee pollinating one.
//!
//! `friendsandfoes-crabs`: the crab. Its size, home and first wave cooldown as spawned; waving at the player; the trip
//! home to lay an egg in sand; dancing to a jukebox and stopping; breeding, which gives it an egg and no young; and a
//! baby growing up, which drops a claw; and climbing out of a pit to go home.
//!
//! `friendsandfoes-penguins`: the penguin. Its breath and wing-flap cooldown as spawned; flapping at the player;
//! laying an egg on open ground; swimming up for air; keeping away from a pufferfish; breeding, which gives it an egg;
//! and swimming beside a player's boat, which lends the player F&F's glide.
//!
//! `friendsandfoes-rascals`: the rascal. Its nod cooldown as spawned; found three times in a pen, nodding and hiding
//! each time and then throwing the player its reward in a bundle, which wins F&F's hide and seek advancement; and three
//! blows from a player, after which it vanishes.
//!
//! `friendsandfoes-glares`: the glare. Its cooldowns as spawned; tamed with glow berries, which wins F&F's taming
//! advancement, and told to sit; eating glow berries it finds dropped; shaking berries off a cave vine; keeping away from a
//! monster; sulking at a dark spot under a roof, which makes a monster glow; and two tamed glares breeding, whose young is
//! theirs too.
//!
//! `friendsandfoes-structures`: the structures' pieces placed with `/place jigsaw` on the flat world, so every block,
//! processor and entity is compared; then the pools that hold F&F's own mobs (moobloom, wildfire, iceologer,
//! illusioner) where the player sees them, and each structure whole, to its full depth, in a square of its own.

use std::net::SocketAddr;
use std::time::Duration;

use calcite_data::Direction;
use calcite_data::entity_data_ids::{BEE_DATA_ANGER_END_TIME, WOLF_DATA_ANGER_END_TIME};
use calcite_data::packets::play::clientbound as play_out;
use calcite_protocol::play;

use super::commands::{resave_chunks, run, step_ticks_at_once};
use super::interaction::{MAIN_HAND, Sequence, select};
use super::mobs::use_on;
use super::join::Session;
use super::normalize::hex;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;
use super::waits::STEP;

pub const BLOCKS_GROUP: &str = "friendsandfoes-blocks";
pub const WORLD_GROUP: &str = "friendsandfoes-world";
pub const STRUCTURES_GROUP: &str = "friendsandfoes-structures";
pub const MOOBLOOMS_GROUP: &str = "friendsandfoes-mooblooms";
pub const CRABS_GROUP: &str = "friendsandfoes-crabs";
pub const PENGUINS_GROUP: &str = "friendsandfoes-penguins";
pub const RASCALS_GROUP: &str = "friendsandfoes-rascals";
pub const GLARES_GROUP: &str = "friendsandfoes-glares";
pub const TUFF_GOLEMS_GROUP: &str = "friendsandfoes-tuff-golems";
pub const BARNACLES_GROUP: &str = "friendsandfoes-barnacles";
pub const ICEOLOGERS_GROUP: &str = "friendsandfoes-iceologers";
pub const ILLUSIONERS_GROUP: &str = "friendsandfoes-illusioners";
pub const MAULERS_GROUP: &str = "friendsandfoes-maulers";
pub const WILDFIRES_GROUP: &str = "friendsandfoes-wildfires";
pub const TOTEMS_GROUP: &str = "friendsandfoes-totems";
pub const ZOMBIE_HORSES_GROUP: &str = "friendsandfoes-zombie-horses";
pub const BEEKEEPERS_GROUP: &str = "friendsandfoes-beekeepers";
pub const CONFIG_GROUP: &str = "friendsandfoes-config";
pub const ILLUSIONER_SWAP_GROUP: &str = "friendsandfoes-illusioner-swap";

const FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "tp @s 0.5 -60 0.5 0 60",
    "gamemode survival",
    "clear",
    "effect give @s haste infinite 255 true",
    "tick freeze",
    "fill -3 -61 1 4 -61 4 minecraft:stone",
    "setblock 1 -61 2 minecraft:sand",
    "setblock 2 -61 2 minecraft:mud",
];
const CRAB_EGGS: &str = "item replace entity @s weapon.mainhand with friendsandfoes:crab_egg 8";
const EMPTY: &str = "item replace entity @s weapon.mainhand with air";
const STACKED: &[&str] = &[
    "execute if block 1 -60 2 friendsandfoes:crab_egg[eggs=2]",
    "execute if block 2 -60 2 friendsandfoes:crab_egg[eggs=1]",
    "execute if block 0 -60 2 friendsandfoes:crab_egg[eggs=1]",
];
const BROKEN: &[&str] = &["execute if block 1 -60 2 friendsandfoes:crab_egg[eggs=1]"];
const GONE: &[&str] = &["execute if block 1 -60 2 minecraft:air"];

const BUTTON: [i32; 3] = [3, -60, 3];
const BUTTON_TOP: [f32; 3] = [0.5, 0.1, 0.5];
const PLACED_BUTTON: &str = "setblock 3 -60 3 friendsandfoes:copper_button[face=floor]";
const PRESSED: &str = "execute if block 3 -60 3 #minecraft:buttons[powered=true]";
const RELEASED: &str = "execute if block 3 -60 3 #minecraft:buttons[powered=false]";
const HONEYCOMB: &str = "item replace entity @s weapon.mainhand with minecraft:honeycomb 2";
const OFFHAND_HONEYCOMB: &[&str] = &["item replace entity @s weapon.mainhand with air", "item replace entity @s weapon.offhand with minecraft:honeycomb"];
const AXE: &str = "item replace entity @s weapon.mainhand with minecraft:iron_axe";
const WAXED: &str = "execute if block 3 -60 3 friendsandfoes:waxed_copper_button";
const PLAIN: &str = "execute if block 3 -60 3 friendsandfoes:copper_button";
const EXPOSED: &str = "setblock 3 -60 3 friendsandfoes:exposed_copper_button[face=floor]";
const HELD: &[&str] = &["data get entity @s SelectedItem", "data get entity @s equipment.offhand"];
/// Longer than any copper button stays pressed.
const RELEASE_TICKS: u64 = 12;

const FAR: &[&str] = &[
    "forceload add 384 -16 431 31",
    "setblock 404 -61 4 minecraft:stone",
    "setblock 404 -60 4 friendsandfoes:penguin_egg",
    "tick rate 10000",
];
/// Each stage waits 8000 ticks and up to 299 more.
const STAGE_TICKS: u64 = 8300;
const CRACKED: [&str; 2] = [
    "execute if block 404 -60 4 friendsandfoes:penguin_egg[hatch=1]",
    "execute if block 404 -60 4 friendsandfoes:penguin_egg[hatch=2]",
];
/// The egg goes, and its next tick, due a random while later, comes and finds nothing: the random's state depends on how
/// many ticks ran before the game froze, so a tick left waiting would differ from run to run.
const EMPTIED: &[&str] = &["setblock 404 -60 4 minecraft:air"];
const CLEARED: &[&str] = &["tick rate 20", "forceload remove 384 -16 431 31", "effect clear @s", "clear"];
const RESAVED: &[&str] = &["4 -60 4", "410 -60 10"];

pub fn compare_blocks(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), BLOCKS_GROUP, &[(OPERATOR, blocks)])
}

fn click(session: &mut Session, hand: &Sequence, label: &str) {
    session.answered(label, &[hand.click(MAIN_HAND, BUTTON, Direction::Up, BUTTON_TOP)]);
}

fn blocks(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    let hand = Sequence::default();
    run(session, FIELD);

    run(session, &[CRAB_EGGS]);
    session.answered("lays a crab egg on sand", &[hand.place_on_top([1, -61, 2])]);
    session.answered("adds a second egg to it", &[hand.place_on_top([1, -61, 2])]);
    session.answered("lays a crab egg on mud", &[hand.place_on_top([2, -61, 2])]);
    session.answered("lays a crab egg on stone", &[hand.place_on_top([0, -61, 2])]);
    run(session, STACKED);
    run(session, &[EMPTY]);
    session.answered("breaks one of two crab eggs", &[hand.start([1, -60, 2])]);
    run(session, BROKEN);
    session.answered("breaks the last crab egg", &[hand.start([1, -60, 2])]);
    run(session, GONE);

    run(session, &[PLACED_BUTTON]);
    click(session, &hand, "presses a copper button");
    run(session, &[PRESSED]);
    step_ticks_at_once(session, RELEASE_TICKS);
    run(session, &[RELEASED, HONEYCOMB]);
    click(session, &hand, "waxes it with honeycomb");
    run(session, &[WAXED]);
    run(session, HELD);
    click(session, &hand, "presses it, waxed, with honeycomb");
    run(session, &[PRESSED]);
    step_ticks_at_once(session, RELEASE_TICKS);
    run(session, &[AXE]);
    click(session, &hand, "takes the wax off with an axe");
    run(session, &[PLAIN]);
    run(session, &[EXPOSED]);
    click(session, &hand, "scrapes an exposed button with an axe");
    run(session, &[PLAIN]);
    run(session, HELD);
    run(session, OFFHAND_HONEYCOMB);
    click(session, &hand, "waxes it with honeycomb in the off hand");
    run(session, &[WAXED]);
    run(session, HELD);

    run(session, FAR);
    for check in CRACKED {
        step_ticks_at_once(session, STAGE_TICKS);
        run(session, &[check]);
    }
    run(session, EMPTIED);
    step_ticks_at_once(session, STAGE_TICKS);
    // While the far square is still loaded: once it is not, `setblock` there finds no chunk.
    resave_chunks(session, RESAVED);
    run(session, CLEARED);
}

/// Long enough for `/locate` to search its hundred chunks around the player: the Fabric server assembles each candidate
/// jigsaw structure as it goes, which takes it minutes.
const LOCATING: Duration = Duration::from_secs(900);
const LOCATED: [&str; 7] = [
    "locate structure friendsandfoes:iceologer_cabin",
    "locate structure friendsandfoes:illusioner_shack",
    "locate structure friendsandfoes:illusioner_training_grounds",
    "locate structure friendsandfoes:beekeeper_hut",
    "locate structure minecraft:village_plains",
    "locate structure minecraft:village_taiga",
    "locate structure minecraft:village_savanna",
];

pub fn compare_world(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), WORLD_GROUP, &[(OPERATOR, world)])
}

/// The world is set up as the vanilla `locate` group sets it up: spawn in the air, ticks frozen and the area around it
/// loaded before anyone joins, so the join holds no entities.
fn world(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    for command in LOCATED {
        session.awaiting_up_to(&format!("/{command}"), &[play::chat_command(command)], answers, STEP, LOCATING);
    }
}

fn answers(entry: &str) -> bool {
    entry.starts_with(&hex(&[play_out::SYSTEM_CHAT as u8]))
}

/// Each structure's pieces, a grid cell apart in the force-loaded square, with the depth that stops short of F&F's
/// own mobs (1, the least `/place jigsaw` takes: the piece and what joins it directly). The flat world's ground is at -61; the citadel's pieces hang in the air, as in the Nether.
const FORCED: &[&str] = &["gamerule random_tick_speed 0", "tick freeze", "forceload add -128 -128 127 127"];
/// Long enough for the force-loaded square's edge chunks to finish their light before anything is placed.
const FORCED_SETTLE: Duration = Duration::from_secs(5);
const PLACED: &[&str] = &[
    // The iceologer cabin's base plate, cabin and campfire; its goats on their own.
    "place jigsaw friendsandfoes:iceologer_cabin/base_plates minecraft:entrance 1 -96 -60 -80",
    "place jigsaw friendsandfoes:iceologer_cabin/entity/goats minecraft:bottom 1 -40 -60 -80",
    // The illusioner shack's base plate with its basement, shack, campfire and wolf fence, and the basement with its
    // villager. (The fence with its wolves is in `OLD_ANGER`.)
    "place jigsaw friendsandfoes:illusioner_shack/base_plates minecraft:entrance 1 0 -60 -80",
    "place jigsaw friendsandfoes:illusioner_shack/shack/basement minecraft:basement 1 96 -60 -80",
    // The training grounds, and a target dummy.
    "place jigsaw friendsandfoes:illusioner_training_grounds/illusioner_training_grounds minecraft:target_dummy_entry 1 -96 -60 -32",
    "place jigsaw friendsandfoes:illusioner_training_grounds/target_dummy minecraft:target_dummy_entry 1 -56 -60 -32",
    // The citadel: its keep, a bridge out to a platform and portal, and a wither skeleton.
    "place jigsaw friendsandfoes:citadel/base_plate minecraft:bridge_beginning_entrance 1 0 -40 -32",
    "place jigsaw friendsandfoes:citadel/bridge/bridge_beginning minecraft:bridge_beginning_entrance 7 -96 -40 48",
    "place jigsaw friendsandfoes:citadel/entity/wither_skeleton minecraft:bottom 1 64 -60 -32",
    // The Beekeeper Hut: its base plate, the hut with its walls and villager, and a tree. (Its beehive pool names
    // templates the mod doesn't have, and nothing uses it. Its bee is in `OLD_ANGER`.)
    "place jigsaw friendsandfoes:beekeeper_hut/base_plate minecraft:entrance 1 -96 -60 96",
    "place jigsaw friendsandfoes:beekeeper_hut/hut/hut minecraft:entrance 1 -48 -60 96",
    "place jigsaw friendsandfoes:beekeeper_hut/feature/tree minecraft:entrance 1 0 -60 96",
    // The buttercup patch. (A village's beekeeper area is in `OLD_ANGER`.)
    "place feature friendsandfoes:buttercup_patch 96 -60 -32",
];
/// Pieces whose mobs were saved by an older version and keep an `AngerTime` of 0, which loading turns into an anger end
/// time of the level's game time then: each server's own clock, which is all that differs. So the mobs' end time is
/// checked against the clock, and cleared before anything else sees it.
const OLD_ANGER: [(&str, &str, u8); 3] = [
    ("place jigsaw friendsandfoes:beekeeper_hut/entity/bee minecraft:bottom 1 48 -60 96", "minecraft:bee", BEE_DATA_ANGER_END_TIME),
    ("place jigsaw friendsandfoes:illusioner_shack/feature/wolf_fence minecraft:plate_entry 1 56 -60 -80", "minecraft:wolf", WOLF_DATA_ANGER_END_TIME),
    ("place template friendsandfoes:village/plains/houses/plains_beekeeper_area 64 -60 32", "minecraft:bee", BEE_DATA_ANGER_END_TIME),
];
const LIGHT_SETTLES: Duration = Duration::from_secs(2);
/// A whole stronghold, in a square of its own: its library has F&F's tuff golem asleep with an enchanted book
/// (`StrongholdGeneratorMixin`), whose draws every later piece in the chunk follows.
const STRONGHOLD_FORCED: &str = "forceload add 512 512 767 767";
/// F&F's own mobs as their structures place them (`finalizeSpawn` with the structure reason), on the free row at z 8:
/// each pool on its own, and a moobloom fence with its moobloom.
const MOBS: &[&str] = &[
    "place jigsaw friendsandfoes:beekeeper_hut/entity/moobloom minecraft:bottom 1 -96 -60 8",
    "place jigsaw friendsandfoes:citadel/entity/wildfire minecraft:bottom 1 -64 -60 8",
    "place jigsaw friendsandfoes:iceologer_cabin/entity/iceologer minecraft:bottom 1 -32 -60 8",
    "place jigsaw friendsandfoes:illusioner_shack/entity/illusioner minecraft:bottom 1 32 -60 8",
    "place jigsaw friendsandfoes:beekeeper_hut/feature/moobloom_fence minecraft:entrance 1 100 -60 0",
];
const MOB_KINDS: [&str; 4] = ["friendsandfoes:moobloom", "friendsandfoes:wildfire", "friendsandfoes:iceologer", "friendsandfoes:illusioner"];
/// Each structure whole, from its start pool to its full depth, mobs included, in a square of its own: the four small
/// ones in its corners, the citadel in the air between them.
const WHOLE_FORCED: &str = "forceload add -768 -768 -513 -513";
const WHOLE: &[&str] = &[
    "place jigsaw friendsandfoes:beekeeper_hut/base_plate minecraft:entrance 5 -744 -60 -744",
    "place jigsaw friendsandfoes:iceologer_cabin/base_plates minecraft:entrance 5 -536 -60 -744",
    "place jigsaw friendsandfoes:illusioner_shack/base_plates minecraft:entrance 5 -744 -60 -536",
    "place jigsaw friendsandfoes:illusioner_training_grounds/illusioner_training_grounds minecraft:target_dummy_entry 5 -536 -60 -536",
    "place jigsaw friendsandfoes:citadel/base_plate minecraft:bridge_beginning_entrance 10 -640 -40 -640",
];
const OLD_ANGER_KINDS: [&str; 2] = ["minecraft:bee", "minecraft:wolf"];
/// What the far mobs are, read back: the player is too far away to be sent them.
fn whole_mobs() -> Vec<String> {
    let mut queries = Vec::new();
    for kind in MOB_KINDS.iter().chain(&["minecraft:villager", "minecraft:wolf", "minecraft:goat", "minecraft:bee", "minecraft:wither_skeleton"]) {
        let near = format!("@e[type={kind},x=-768,z=-768,dx=256,dy=400,dz=256,y=-64,sort=nearest,limit=1]");
        queries.push(format!("execute if entity @e[type={kind},x=-768,z=-768,dx=256,dy=400,dz=256,y=-64]"));
        for path in ["Pos", "Health", "equipment"] {
            queries.push(format!("data get entity {near} {path}"));
        }
    }
    queries.push("data get entity @e[type=friendsandfoes:moobloom,x=-768,z=-768,dx=256,dy=400,dz=256,y=-64,sort=nearest,limit=1] Variant".to_owned());
    queries
}
const STRONGHOLD: &[&str] = &[
    "place structure minecraft:stronghold 640 -60 640",
    "execute if entity @e[type=friendsandfoes:tuff_golem]",
    "data get entity @e[type=friendsandfoes:tuff_golem,limit=1] equipment",
    "data get entity @e[type=friendsandfoes:tuff_golem,limit=1] Pos",
    "data get entity @e[type=friendsandfoes:tuff_golem,limit=1] Pose",
];
/// Its chunks' sky light takes a while, longer while other groups run.
const STRONGHOLD_LIGHT_SETTLES: Duration = Duration::from_secs(8);

pub fn compare_structures(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), STRUCTURES_GROUP, &[(OPERATOR, structures)])
}

fn structures(session: &mut Session) {
    run(session, FORCED);
    session.step("lets the forced chunks settle", &[], FORCED_SETTLE);
    for (placed, kind, slot) in OLD_ANGER {
        place_with_old_anger(session, placed, kind, slot);
    }
    run(session, PLACED);
    run(session, MOBS);
    for kind in MOB_KINDS {
        run(session, &[&format!("execute if entity @e[type={kind},z=-8,dz=24,x=-128,dx=256,y=-64,dy=20]")]);
    }
    session.step("lets the light settle", &[], LIGHT_SETTLES);
    run(session, &[STRONGHOLD_FORCED]);
    session.step("lets the stronghold's chunks settle", &[], FORCED_SETTLE);
    run(session, STRONGHOLD);
    session.step("lets the stronghold's light settle", &[], STRONGHOLD_LIGHT_SETTLES);
    run(session, &[WHOLE_FORCED]);
    session.step("lets the far square settle", &[], FORCED_SETTLE);
    run(session, WHOLE);
    // The whole structures' bees and wolves were saved by an older version too (`OLD_ANGER`): their anger ends at each
    // server's own clock, so it goes before the world is saved.
    session.transcript.hide_system_chat = true;
    run(session, &OLD_ANGER_KINDS.map(|kind| format!("execute as @e[type={kind}] run data merge entity @s {{anger_end_time:-1L}}")).each_ref().map(String::as_str));
    session.transcript.hide_system_chat = false;
    let queries = whole_mobs();
    run(session, &queries.iter().map(String::as_str).collect::<Vec<_>>());
    session.step("lets the far square's light settle", &[], STRONGHOLD_LIGHT_SETTLES);
}

fn place_with_old_anger(session: &mut Session, placed: &str, kind: &str, slot: u8) {
    session.transcript.dropped_data = vec![slot];
    run(session, &[placed, "scoreboard objectives add anger dummy"]);
    // Those placed before are settled and tagged so: their scores would hold each server's clock.
    let fresh = format!("@e[type={kind},tag=!{SETTLED}]");
    // Their answers hold each server's clock, or name the mobs by their UUIDs.
    let clocks = [
        "execute store result score #now anger run time query gametime".to_owned(),
        format!("execute as {fresh} store result score @s anger run data get entity @s anger_end_time"),
        format!("execute as {fresh} run scoreboard players operation @s anger -= #now anger"),
    ];
    session.transcript.hide_system_chat = true;
    run(session, &clocks.each_ref().map(String::as_str));
    session.transcript.hide_system_chat = false;
    run(session, &[&format!("execute as {fresh} if score @s anger matches 0")]);
    session.transcript.hide_system_chat = true;
    run(session, &[&format!("execute as {fresh} run data merge entity @s {{anger_end_time:-1L,Tags:[\"{SETTLED}\"]}}")]);
    session.transcript.hide_system_chat = false;
    run(session, &["scoreboard objectives remove anger"]);
    session.transcript.dropped_data = Vec::new();
}

/// The tag `place_with_old_anger` gives the mobs it settled.
const SETTLED: &str = "old_anger_settled";

const MOOBLOOM_SETTLE: Duration = Duration::from_millis(1500);
const BOWLS: i16 = 0;
const SHEARS: i16 = 1;
const BUCKET: i16 = 2;
const DANDELIONS: i16 = 3;
const WHEAT: i16 = 4;
const SPAWN_EGG: i16 = 5;
const MOOBLOOM: i32 = 0;
const HERD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "tp @s 0.5 -60 0.5 0 0",
    "gamemode survival",
    "clear @s",
    "give @s minecraft:bowl 2",
    "give @s minecraft:shears",
    "give @s minecraft:bucket",
    "give @s minecraft:dandelion 2",
    "give @s minecraft:wheat 2",
    "give @s friendsandfoes:moobloom_spawn_egg",
    "tick freeze",
];
/// The first is finalized, so its variant comes from the biome; the others are read from their data.
const MOOBLOOMS: &[&str] = &[
    "summon friendsandfoes:moobloom 4.5 -60 1.5",
    r#"summon friendsandfoes:moobloom 4.5 -60 -1.5 {NoAI:1b,Variant:"poppy",Age:-24000}"#,
    r#"summon friendsandfoes:moobloom 1.7 -60 0.5 {NoAI:1b,Variant:"lilac",CustomName:"Bloom",Health:7f,PersistenceRequired:1b,Invulnerable:1b,Rotation:[30f,5f]}"#,
    r#"summon friendsandfoes:moobloom -1.5 -60 2.5 {NoAI:1b,Variant:"nosuch"}"#,
];
const DESCRIBED: &[&str] = &[
    "execute as @e[type=friendsandfoes:moobloom,nbt=!{NoAI:1b}] run data merge entity @s {NoAI:1b,Tags:[\"drawn\"]}",
    "data get entity @e[tag=drawn,limit=1] Variant",
    "data get entity @e[tag=drawn,limit=1] Flower",
    "data get entity @e[type=friendsandfoes:moobloom,nbt={Variant:\"buttercup\"},limit=1] Flower",
];
const SHORN: &[&str] = &[
    "data get entity @e[type=minecraft:cow,limit=1] Health",
    "data get entity @e[type=minecraft:cow,limit=1] CustomName",
    "data get entity @e[type=minecraft:cow,limit=1] Invulnerable",
    "data get entity @e[type=minecraft:cow,limit=1] PersistenceRequired",
    "data get entity @e[type=minecraft:cow,limit=1] Rotation",
    // The five lilacs it drops are in the player's hands by now: counted, not taken.
    "clear @s minecraft:lilac 0",
    // The cow has a cow's AI, which, over ticks run as fast as they go, looks at the player as the player's packets
    // happen to land: different from run to run on either server.
    "data merge entity @e[type=minecraft:cow,limit=1] {NoAI:1b}",
];
const HATCHED: &[&str] = &[
    "execute as @e[type=friendsandfoes:moobloom,nbt=!{NoAI:1b}] run data merge entity @s {NoAI:1b,Tags:[\"hatched\"]}",
    "data get entity @e[tag=hatched,limit=1] Variant",
    "data get entity @e[tag=drawn,limit=1] InLove",
];
/// Mooblooms out of sight, so that no mob's tracker sends during the sprint: which of its ticks one sends in depends on
/// when the step lands. A flower, a tall flower, and a calf, which plants nothing.
const PLANTERS: &[&str] = &[
    "forceload add 384 -16 431 31",
    r#"summon friendsandfoes:moobloom 400.5 -60 0.5 {NoAI:1b,Variant:"dandelion"}"#,
    r#"summon friendsandfoes:moobloom 403.5 -60 0.5 {NoAI:1b,Variant:"lilac"}"#,
    r#"summon friendsandfoes:moobloom 406.5 -60 0.5 {NoAI:1b,Variant:"poppy",Age:-24000}"#,
    "tick rate 10000",
];
/// About three times the ticks an adult takes, on average, to plant its flower.
const PLANTING_TICKS: u64 = 18000;
const PLANTED: &[&str] = &[
    "tick rate 20",
    "execute if block 400 -60 0 minecraft:dandelion",
    "execute if block 403 -60 0 minecraft:lilac[half=lower]",
    "execute if block 403 -59 0 minecraft:lilac[half=upper]",
    "execute if block 406 -60 0 minecraft:air",
    "gamerule mob_drops false",
    "kill @e[type=friendsandfoes:moobloom]",
];
/// A bee beside an adult moobloom, out of sight as the planters were: F&F gives every bee a goal to pollinate the
/// nearest adult moobloom.
const POLLINATORS: &[&str] = &[
    r#"summon friendsandfoes:moobloom 410.5 -60 16.5 {NoAI:1b,Variant:"dandelion",Tags:["pollinated"]}"#,
    r#"summon minecraft:bee 413.5 -58 16.5 {Tags:["pollinator"]}"#,
    "tick rate 10000",
];
const POLLINATING_TICKS: u64 = 1200;
const POLLINATED: &[&str] = &[
    "tick rate 20",
    "data get entity @e[tag=pollinator,limit=1] HasNectar",
    "data get entity @e[tag=pollinator,limit=1] Pos",
    "kill @e[tag=pollinator]",
    "kill @e[tag=pollinated]",
    "forceload remove 384 -16 431 31",
];

pub fn compare_mooblooms(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), MOOBLOOMS_GROUP, &[(OPERATOR, mooblooms)])
}

/// Runs the commands, and gives the ids of the mooblooms they summon, in order.
fn summon(session: &mut Session, commands: &[&str]) -> Vec<i32> {
    let kind = calcite_data::entity_type_id("friendsandfoes:moobloom").expect("the modpack has the moobloom") as i32;
    let before = session.transcript.spawned.len();
    run(session, commands);
    session.transcript.spawned[before..].iter().filter(|(_, spawned)| *spawned == kind).map(|(id, _)| *id).collect()
}

fn use_on_moobloom(session: &mut Session, label: &str, slot: i16, target: i32) {
    session.step(label, &[select(slot), use_on(target)], MOOBLOOM_SETTLE);
}

fn mooblooms(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    run(session, HERD);
    run(session, PLANTERS);
    step_ticks_at_once(session, PLANTING_TICKS);
    run(session, PLANTED);
    run(session, POLLINATORS);
    step_ticks_at_once(session, POLLINATING_TICKS);
    run(session, POLLINATED);
    let herd = summon(session, MOOBLOOMS);
    run(session, DESCRIBED);
    use_on_moobloom(session, "feeds a dandelion to a moobloom of no known variant", DANDELIONS, herd[3]);
    use_on_moobloom(session, "feeds another dandelion to the dandelion moobloom", DANDELIONS, herd[3]);
    use_on_moobloom(session, "milks stew from a moobloom with a bowl", BOWLS, herd[MOOBLOOM as usize]);
    use_on_moobloom(session, "can't milk stew from a calf", BOWLS, herd[1]);
    use_on_moobloom(session, "milks a moobloom with a bucket", BUCKET, herd[MOOBLOOM as usize]);
    use_on_moobloom(session, "can't shear a calf", SHEARS, herd[1]);
    use_on_moobloom(session, "shears a named moobloom into a cow", SHEARS, herd[2]);
    run(session, SHORN);
    use_on_moobloom(session, "feeds a moobloom wheat", WHEAT, herd[MOOBLOOM as usize]);
    let hand = Sequence::default();
    session.step("hatches a moobloom from a spawn egg", &[select(SPAWN_EGG), hand.place_on_top([-1, -61, -2])], MOOBLOOM_SETTLE);
    run(session, HATCHED);
}

const CRAB_SETTLE: Duration = Duration::from_millis(1500);
const CRAB_FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "tp @s 0.5 -60 0.5 0 0",
    "gamemode survival",
    "clear @s",
    "give @s minecraft:kelp 2",
    "give @s minecraft:music_disc_13",
    "tick freeze",
];
/// The first is finalized, so it takes a size, a home and a wave cooldown; the others are read from their data.
const SPAWNED_CRABS: &[&str] = &[
    "summon friendsandfoes:crab 1.5 -60 2.5",
    r#"summon friendsandfoes:crab -6.5 -60 6.5 {NoAI:1b,Size:"small",HasEgg:1b,Home:{x:1.5d,y:-60d,z:2.5d}}"#,
];
const DESCRIBED_CRABS: &[&str] = &[
    "execute as @e[type=friendsandfoes:crab,nbt=!{NoAI:1b}] run data merge entity @s {NoAI:1b,Tags:[\"spawned\"]}",
    "data get entity @e[tag=spawned,limit=1] Size",
    "data get entity @e[tag=spawned,limit=1] Home",
    "data get entity @e[tag=spawned,limit=1] Brain",
    "data get entity @e[type=friendsandfoes:crab,nbt={Size:\"small\"},limit=1] Home",
];
const KELP: i16 = 0;
const DISC: i16 = 1;
const EMPTY_CRAB_HAND: i16 = 2;
/// Summoned from data, it has no wave cooldown, so it waves at the first player it sees.
const WAVER: &[&str] = &[r#"summon friendsandfoes:crab 4.5 -60 -1.5 {Size:"medium",Tags:["waver"],Rotation:[90f,0f]}"#];
const WAVE_TICKS: u64 = 60;
const WAVED: &[&str] = &["data get entity @e[tag=waver,limit=1] Brain", "data merge entity @e[tag=waver,limit=1] {NoAI:1b}"];
/// A crab with an egg, home on a patch of sand: it looks for a burrow there, walks to it and lays.
const NESTING: &[&str] = &[
    "fill 8 -61 -6 12 -61 -2 minecraft:sand",
    r#"summon friendsandfoes:crab 10.5 -60 -4.5 {HasEgg:1b,Home:{x:10.5d,y:-60d,z:-4.5d},Tags:["nester"]}"#,
];
const NESTING_TICKS: u64 = 240;
const LAYING_PARTICLES_EVERY: i64 = 5;
/// A translation's `with` list holding one long, as `time query gametime` replies.
const LONG_ARGUMENT: &str = "090004776974680400000001";
const NESTED: &[&str] = &[
    "data get entity @e[tag=nester,limit=1] HasEgg",
    "execute if block 9 -60 -5 friendsandfoes:crab_egg",
    "data merge entity @e[tag=nester,limit=1] {NoAI:1b}",
];
const JUKEBOX: [i32; 3] = [-4, -61, -3];
const DANCERS: &[&str] = &[
    "setblock -4 -61 -3 minecraft:jukebox",
    r#"summon friendsandfoes:crab -6.5 -60 -1.5 {Tags:["dancer"],Brain:{memories:{"friendsandfoes:crab_wave_cooldown":{value:6000}}}}"#,
];
const DANCE_TICKS: u64 = 40;
const DANCING: &[&str] = &["data get entity @e[tag=dancer,limit=1] Pos", "setblock -4 -61 -3 minecraft:stone"];
const STOP_DANCING_TICKS: u64 = 40;
const DANCED: &[&str] = &[
    "data get entity @e[tag=dancer,limit=1] Pos",
    "data get entity @e[tag=dancer,limit=1] Rotation",
    "data merge entity @e[tag=dancer,limit=1] {NoAI:1b}",
];
const LOVERS: &[&str] = &[
    r#"summon friendsandfoes:crab -2.5 -60 -6.5 {InLove:600,Tags:["lover"],Brain:{memories:{"friendsandfoes:crab_wave_cooldown":{value:6000}}}}"#,
    r#"summon friendsandfoes:crab -1.5 -60 -6.5 {InLove:600,Tags:["lover"],Brain:{memories:{"friendsandfoes:crab_wave_cooldown":{value:6000}}}}"#,
];
const LOVE_TICKS: u64 = 160;
const LOVED: &[&str] = &[
    "execute if entity @e[tag=lover,nbt={HasEgg:1b}]",
    "execute as @e[tag=lover] run data merge entity @s {NoAI:1b}",
];
const GROWING: &[&str] = &[r#"summon friendsandfoes:crab 4.5 -60 -6.5 {NoAI:1b,Age:-3,Tags:["grower"]}"#];
const GROWING_TICKS: u64 = 5;
const GROWN: &[&str] = &["execute if entity @e[type=minecraft:item,nbt={Item:{id:\"friendsandfoes:crab_claw\"}}]"];
/// A crab in a walled pit, its home outside and an egg to lay there: it climbs out to go home.
const CLIMBER: &[&str] = &[
    "fill 18 -60 -2 22 -59 2 minecraft:stone",
    "fill 19 -60 -1 21 -59 1 minecraft:air",
    r#"summon friendsandfoes:crab 20.5 -60 0.5 {HasEgg:1b,Home:{x:25.5d,y:-60d,z:0.5d},Tags:["climber"],Brain:{memories:{"friendsandfoes:crab_wave_cooldown":{value:6000}}}}"#,
];
const CLIMBING_TICKS: u64 = 120;
const CLIMBED: &[&str] = &["data get entity @e[tag=climber,limit=1] Pos", "data get entity @e[tag=climber,limit=1] HasEgg"];

pub fn compare_crabs(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), CRABS_GROUP, &[(OPERATOR, crabs)])
}

fn crabs(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    run(session, CRAB_FIELD);
    let spawned = summon_kind(session, "friendsandfoes:crab", SPAWNED_CRABS);
    run(session, DESCRIBED_CRABS);
    session.step("feeds a crab kelp", &[select(KELP), use_on(spawned[0])], CRAB_SETTLE);
    run(session, &["data get entity @e[tag=spawned,limit=1] InLove"]);
    // Kelp in hand would draw every crab to the player, where they would push each other on every tick.
    session.step("empties its hand", &[select(EMPTY_CRAB_HAND)], CRAB_SETTLE);
    run(session, WAVER);
    step_ticks_at_once(session, WAVE_TICKS);
    run(session, WAVED);
    // Laying sends particles on game ticks that are multiples of 5, and the two servers' clocks differ.
    align_clock(session, LAYING_PARTICLES_EVERY);
    run(session, NESTING);
    step_ticks_at_once(session, NESTING_TICKS);
    run(session, NESTED);
    // Its head turns through the steps' ends, where the two servers' trackers send its turns a tick or two apart.
    let dancer = summon_kind(session, "friendsandfoes:crab", DANCERS);
    session.transcript.hidden_movers.extend(&dancer);
    let hand = Sequence::default();
    session.step("plays a disc in the jukebox", &[select(DISC), hand.click(MAIN_HAND, JUKEBOX, Direction::Up, [0.5, 1.0, 0.5])], CRAB_SETTLE);
    step_ticks_at_once(session, DANCE_TICKS);
    run(session, DANCING);
    step_ticks_at_once(session, STOP_DANCING_TICKS);
    run(session, DANCED);
    session.transcript.hidden_movers.retain(|mover| !dancer.contains(mover));
    run(session, LOVERS);
    step_ticks_at_once(session, LOVE_TICKS);
    run(session, LOVED);
    run(session, GROWING);
    step_ticks_at_once(session, GROWING_TICKS);
    run(session, GROWN);
    run(session, CLIMBER);
    step_ticks_at_once(session, CLIMBING_TICKS);
    run(session, CLIMBED);
}

/// Steps the clock to the next multiple of `period`, which the two servers do not share, and leaves the steps out of
/// the transcript and the console. Freezing again reseeds the level's random in a seeded scene, as the steps drew from
/// it.
fn align_clock(session: &mut Session, period: i64) {
    let before = session.transcript.packets.len();
    run(session, &["gamerule log_admin_commands false", "time query gametime"]);
    let time = session.transcript.packets[before..]
        .iter()
        .find_map(|packet| packet.find(LONG_ARGUMENT).map(|at| &packet[at + LONG_ARGUMENT.len()..][..16]))
        .and_then(|value| i64::from_str_radix(value, 16).ok())
        .expect("the server tells the game time");
    let ticks = period + (period - time % period) % period;
    step_ticks_at_once(session, ticks as u64);
    run(session, &["tick freeze", "gamerule log_admin_commands true"]);
    session.transcript.packets.truncate(before);
}

/// Runs the commands, and gives the ids of the entities of that type they summon, in order.
fn summon_kind(session: &mut Session, kind: &str, commands: &[&str]) -> Vec<i32> {
    let kind = calcite_data::entity_type_id(kind).expect("the modpack has the mob") as i32;
    let before = session.transcript.spawned.len();
    run(session, commands);
    session.transcript.spawned[before..].iter().filter(|(_, spawned)| *spawned == kind).map(|(id, _)| *id).collect()
}

const PENGUIN_FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "tp @s 0.5 -60 0.5 0 0",
    "gamemode survival",
    "clear @s",
    "give @s minecraft:cod 2",
    "tick freeze",
];
/// Within reach, to be fed.
const SPAWNED_PENGUINS: &[&str] = &["summon friendsandfoes:penguin 1.5 -60 2.5"];
const DESCRIBED_PENGUINS: &[&str] = &[
    "execute as @e[type=friendsandfoes:penguin,nbt=!{NoAI:1b}] run data merge entity @s {NoAI:1b,Tags:[\"spawned\"]}",
    "data get entity @e[tag=spawned,limit=1] Brain",
    "data get entity @e[tag=spawned,limit=1] Air",
];
const COD: i16 = 0;
const EMPTY_HAND: i16 = 1;
const COOLED: &str = r#"Brain:{memories:{"friendsandfoes:penguin_wing_flap_cooldown":{value:6000}}}"#;
/// Summoned from data, it has no cooldown, so it flaps at the first player it sees who isn't holding fish.
const FLAPPER: &[&str] = &[r#"summon friendsandfoes:penguin 4.5 -60 1.5 {Tags:["flapper"],Rotation:[90f,0f]}"#];
const FLAP_TICKS: u64 = 120;
const FLAPPED: &[&str] = &["data get entity @e[tag=flapper,limit=1] Brain", "data merge entity @e[tag=flapper,limit=1] {NoAI:1b}"];
/// A roof of cobwebs leaves no spot to lay on, but a patch beside the penguin: penguins walk slowly to their spot.
const NESTING_ROOF: &[&str] = &["fill -6 -59 -21 27 -59 12 minecraft:cobweb", "fill 9 -59 -6 11 -59 -4 minecraft:air"];
const PENGUIN_NESTING_TICKS: u64 = 300;
const PENGUIN_NESTED: &[&str] = &[
    "data get entity @e[tag=nester,limit=1] HasEgg",
    "data get entity @e[tag=nester,limit=1] InLove",
    "fill 9 -60 -6 11 -60 -4 minecraft:air replace friendsandfoes:penguin_egg",
    "data merge entity @e[tag=nester,limit=1] {NoAI:1b}",
    "fill -6 -59 -21 27 -59 12 minecraft:air replace minecraft:cobweb",
];
const SWIMMER_POOL: &[&str] = &["fill 12 -63 8 16 -61 12 minecraft:water"];
const SWIM_TICKS: u64 = 80;
const SWUM: &[&str] = &["data get entity @e[tag=swimmer,limit=1] Air", "data get entity @e[tag=swimmer,limit=1] Pos", "data merge entity @e[tag=swimmer,limit=1] {NoAI:1b}"];
/// A drowned in the shade, so the sun doesn't burn it, in plain sight of the penguin.
const SHADED_DROWNED: &[&str] = &["setblock -5 -58 8 minecraft:stone", r#"summon minecraft:drowned -4.5 -60 8.5 {NoAI:1b,PersistenceRequired:1b}"#];
const AVOID_TICKS: u64 = 60;
const AVOIDED: &[&str] = &["data get entity @e[tag=avoider,limit=1] Pos", "data merge entity @e[tag=avoider,limit=1] {NoAI:1b}"];
const PENGUIN_LOVE_TICKS: u64 = 160;
const PENGUIN_LOVED: &[&str] = &[
    "execute if entity @e[tag=penguin_lover,nbt={HasEgg:1b}]",
    "execute as @e[tag=penguin_lover] run data merge entity @s {NoAI:1b}",
];
/// A boat afloat on the pool, with the player aboard.
const BOATING: &[&str] = &["summon minecraft:oak_boat 14.5 -60.5 10.5", "ride @s mount @e[type=minecraft:oak_boat,limit=1]"];
const BOAT_TICKS: u64 = 200;
const BOATED: &[&str] = &[
    "data get entity @s active_effects",
    "ride @s dismount",
];

pub fn compare_penguins(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), PENGUINS_GROUP, &[(OPERATOR, penguins)])
}

fn penguins(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    run(session, PENGUIN_FIELD);
    let spawned = summon_kind(session, "friendsandfoes:penguin", SPAWNED_PENGUINS);
    run(session, DESCRIBED_PENGUINS);
    session.step("feeds a penguin cod", &[select(COD), use_on(spawned[0])], CRAB_SETTLE);
    run(session, &["data get entity @e[tag=spawned,limit=1] InLove"]);
    session.step("empties its hand", &[select(EMPTY_HAND)], CRAB_SETTLE);
    run(session, FLAPPER);
    step_ticks_at_once(session, FLAP_TICKS);
    run(session, FLAPPED);
    run(session, NESTING_ROOF);
    run(session, &[&format!(r#"summon friendsandfoes:penguin 10.5 -60 -4.5 {{HasEgg:1b,Tags:["nester"],{COOLED}}}"#)]);
    step_ticks_at_once(session, PENGUIN_NESTING_TICKS);
    run(session, PENGUIN_NESTED);
    run(session, SWIMMER_POOL);
    run(session, &[&format!(r#"summon friendsandfoes:penguin 14.5 -63 10.5 {{Air:100s,Tags:["swimmer"],{COOLED}}}"#)]);
    step_ticks_at_once(session, SWIM_TICKS);
    run(session, SWUM);
    run(session, SHADED_DROWNED);
    run(session, &[&format!(r#"summon friendsandfoes:penguin -8.5 -60 8.5 {{Tags:["avoider"],{COOLED}}}"#)]);
    step_ticks_at_once(session, AVOID_TICKS);
    run(session, AVOIDED);
    run(session, &[
        &format!(r#"summon friendsandfoes:penguin -2.5 -60 -6.5 {{InLove:600,Tags:["penguin_lover"],{COOLED}}}"#),
        &format!(r#"summon friendsandfoes:penguin -1.5 -60 -6.5 {{InLove:600,Tags:["penguin_lover"],{COOLED}}}"#),
    ]);
    step_ticks_at_once(session, PENGUIN_LOVE_TICKS);
    run(session, PENGUIN_LOVED);
    run(session, &[&format!(r#"summon friendsandfoes:penguin 13.5 -62 9.5 {{Tags:["companion"],{COOLED}}}"#)]);
    run(session, BOATING);
    step_ticks_at_once(session, BOAT_TICKS);
    run(session, BOATED);
}

const RASCAL_FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "tp @s 0.5 -60 0.5 0 0",
    "gamemode survival",
    "clear @s",
    "tick freeze",
];
const SPAWNED_RASCAL: &[&str] = &["summon friendsandfoes:rascal 12.5 -60 12.5", "execute as @e[type=friendsandfoes:rascal] run data merge entity @s {NoAI:1b,Tags:[\"spawned\"]}"];
const DESCRIBED_RASCAL: &[&str] = &["data get entity @e[tag=spawned,limit=1] Brain"];
/// A glass pen about the player, so a rascal that hides can't run far from the one who found it.
const RASCAL_PEN: &[&str] = &["fill -4 -60 -4 4 -59 4 minecraft:glass", "fill -3 -60 -3 3 -59 3 minecraft:air"];
/// Summoned from data, it has no nod cooldown, so the player beside it has found it at once.
const HIDER: &[&str] = &[r#"summon friendsandfoes:rascal 2.5 -60 0.5 {Tags:["hider"]}"#];
const FIRST_ROUND_TICKS: u64 = 120;
const FIRST_ROUND: &[&str] = &[
    "data get entity @e[tag=hider,limit=1] Brain",
    "data get entity @e[tag=hider,limit=1] active_effects",
    "data get entity @e[tag=hider,limit=1] Pos",
];
/// Two more rounds, each after ten seconds of hiding and ten of cooling down, in steps the harness can follow.
const LAST_ROUNDS_STEPS: usize = 4;
const LAST_ROUNDS_TICKS: u64 = 200;
const LAST_ROUNDS: &[&str] = &["execute if entity @e[tag=hider]", "clear @s minecraft:bundle"];
const PUNCHED: &[&str] = &[r#"summon friendsandfoes:rascal 1.5 -60 2.5 {Tags:["punched"],Brain:{memories:{"friendsandfoes:rascal_nod_cooldown":{value:6000}}}}"#];
const PUNCH_SETTLE: Duration = Duration::from_millis(1500);

pub fn compare_rascals(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), RASCALS_GROUP, &[(OPERATOR, rascals)])
}

fn rascals(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    run(session, RASCAL_FIELD);
    run(session, SPAWNED_RASCAL);
    run(session, DESCRIBED_RASCAL);
    run(session, RASCAL_PEN);
    // It runs about the pen through the steps' ends, where the two servers' trackers send its moves a tick apart: where
    // it ends up is read from its data instead.
    let hider = summon_kind(session, "friendsandfoes:rascal", HIDER);
    session.transcript.hidden_movers.extend(&hider);
    step_ticks_at_once(session, FIRST_ROUND_TICKS);
    run(session, FIRST_ROUND);
    for _ in 0..LAST_ROUNDS_STEPS {
        step_ticks_at_once(session, LAST_ROUNDS_TICKS);
    }
    run(session, LAST_ROUNDS);
    let punched = summon_kind(session, "friendsandfoes:rascal", PUNCHED);
    // It turns to the player across the short steps' ends, which the two servers' trackers send a tick apart.
    session.transcript.hidden_movers.extend(&punched);
    for blow in 1..=3 {
        session.step(&format!("punches the rascal ({blow})"), &[play::attack(punched[0]), super::sight::punch()], PUNCH_SETTLE);
        step_ticks_at_once(session, 10);
    }
    run(session, &["execute if entity @e[tag=punched]"]);
}

const GLARE_FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "tp @s 0.5 -60 0.5 0 0",
    "gamemode survival",
    "clear @s",
    "give @s minecraft:glow_berries 16",
    "tick freeze",
];
/// The test player's UUID, Operator's, for the glares it already owns.
const OPERATOR_UUID: &str = "[I;-982590778,288635462,-1486187044,-1744291595]";
/// Cooldowns long enough that a glare does nothing of its own but what a scene asks.
const GLARE_QUIET: &str = r#""friendsandfoes:glare_dark_spot_locating_cooldown":{value:6000},"friendsandfoes:glare_locating_glow_berries_cooldown":{value:6000}"#;
const SPAWNED_GLARE: &[&str] = &["summon friendsandfoes:glare 12.5 -59 12.5", "execute as @e[type=friendsandfoes:glare] run data merge entity @s {NoAI:1b,Tags:[\"spawned\"]}"];
const DESCRIBED_GLARE: &[&str] = &["data get entity @e[tag=spawned,limit=1] Brain", "data get entity @e[tag=spawned,limit=1] Health"];
const BERRIES: i16 = 0;
const EMPTY_GLARE_HAND: i16 = 1;
const GLARE_SETTLE: Duration = Duration::from_millis(1500);
const TAMED: &[&str] = &["data get entity @e[tag=wild,limit=1] Owner", "data get entity @e[tag=wild,limit=1] Health", "data get entity @e[tag=wild,limit=1] Sitting"];
const SAT: &[&str] = &["data get entity @e[tag=wild,limit=1] Sitting"];
const PICKUP_TICKS: u64 = 20;
const PICKED: &[&str] = &[
    "execute if entity @e[type=minecraft:item,nbt={Item:{id:\"minecraft:glow_berries\",count:2}}]",
    "data get entity @e[tag=picker,limit=1] Health",
    "data merge entity @e[tag=picker,limit=1] {NoAI:1b}",
    // What it left would draw the next glare.
    "kill @e[type=minecraft:item]",
];
const CAVE_VINE: &[&str] = &["setblock 10 -57 -4 minecraft:stone", "setblock 10 -58 -4 minecraft:cave_vines[berries=true]"];
const SHAKE_TICKS: u64 = 200;
const SHAKE_STEPS: usize = 2;
const SHOOK: &[&str] = &["execute if block 10 -58 -4 minecraft:cave_vines[berries=false]", "data merge entity @e[tag=shaker,limit=1] {NoAI:1b}"];
const AVOID_GLARE_TICKS: u64 = 60;
const AVOIDED_GLARE: &[&str] = &["data get entity @e[tag=wary,limit=1] Pos", "data merge entity @e[tag=wary,limit=1] {NoAI:1b}", "kill @e[tag=scary]"];
/// A roof the sun can't reach under, where blocks are dark and a husk stands to be shown.
const DARK_ROOM: &[&str] = &["fill -14 -57 -14 -4 -57 -4 minecraft:stone", r#"summon minecraft:husk -10.5 -60 -10.5 {NoAI:1b,PersistenceRequired:1b,Tags:["shown"]}"#];
const DARK_TICKS: u64 = 200;
/// The glow lasts ten seconds from when the glare sulks, which is within the first step.
const GLOWING: &[&str] = &["data get entity @e[tag=shown,limit=1] active_effects"];
const SHOWN: &[&str] = &["data merge entity @e[tag=wild,limit=1] {NoAI:1b}"];
const GLARE_LOVE_TICKS: u64 = 160;
const GLARE_LOVED: &[&str] = &[
    "data get entity @e[type=friendsandfoes:glare,tag=!glare_lover,tag=!wild,tag=!picker,tag=!shaker,tag=!wary,tag=!spawned,limit=1] Age",
    "execute if entity @e[type=friendsandfoes:glare,nbt={Owner:[I;-982590778,288635462,-1486187044,-1744291595]},tag=!glare_lover,tag=!wild]",
];

pub fn compare_glares(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), GLARES_GROUP, &[(OPERATOR, glares)])
}

fn glares(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    let glare = calcite_data::entity_type_id("friendsandfoes:glare").expect("the modpack has the glare") as i32;
    // Glares fly about through the steps' ends, where the two servers' trackers send their moves a tick apart.
    session.transcript.hidden_mover_kinds.push(glare);
    // A glare's first tick instantiates its movement speed (`removeFrost`), which the tracker sends on its own beat.
    session.transcript.attributes_last = true;
    run(session, GLARE_FIELD);
    run(session, SPAWNED_GLARE);
    run(session, DESCRIBED_GLARE);
    let wild = summon_kind(session, "friendsandfoes:glare", &[&format!(r#"summon friendsandfoes:glare 1.5 -60 2.5 {{NoAI:1b,Tags:["wild"],Brain:{{memories:{{{GLARE_QUIET}}}}}}}"#)]);
    for attempt in 1..=6 {
        session.step(&format!("feeds the wild glare glow berries ({attempt})"), &[select(BERRIES), use_on(wild[0])], GLARE_SETTLE);
    }
    run(session, TAMED);
    session.step("tells it to sit", &[select(EMPTY_GLARE_HAND), use_on(wild[0])], GLARE_SETTLE);
    run(session, SAT);
    run(session, &[
        &format!(r#"summon friendsandfoes:glare 4.5 -59 4.5 {{Health:5f,Tags:["picker"],Brain:{{memories:{{{GLARE_QUIET}}}}}}}"#),
        r#"summon minecraft:item 4.5 -59 4.5 {Item:{id:"minecraft:glow_berries",count:3},PickupDelay:0}"#,
    ]);
    step_ticks_at_once(session, PICKUP_TICKS);
    run(session, PICKED);
    run(session, CAVE_VINE);
    run(session, &[r#"summon friendsandfoes:glare 10.5 -59 -2.5 {Tags:["shaker"],Brain:{memories:{"friendsandfoes:glare_dark_spot_locating_cooldown":{value:6000},"minecraft:item_pickup_cooldown_ticks":{value:6000}}}}"#]);
    for _ in 0..SHAKE_STEPS {
        step_ticks_at_once(session, SHAKE_TICKS);
    }
    run(session, SHOOK);
    run(session, &[
        r#"summon minecraft:husk 16.5 -60 8.5 {NoAI:1b,PersistenceRequired:1b,Tags:["scary"]}"#,
        &format!(r#"summon friendsandfoes:glare 14.5 -59 8.5 {{Tags:["wary"],Brain:{{memories:{{{GLARE_QUIET}}}}}}}"#),
    ]);
    step_ticks_at_once(session, AVOID_GLARE_TICKS);
    run(session, AVOIDED_GLARE);
    run(session, DARK_ROOM);
    run(session, &[
        "tp @e[tag=wild,limit=1] -8.5 -59 -8.5",
        "data merge entity @e[tag=wild,limit=1] {NoAI:0b,Sitting:0b}",
        // A merge keeps memories it does not name, so the quiet cooldown goes on its own.
        r#"data remove entity @e[tag=wild,limit=1] Brain.memories."friendsandfoes:glare_dark_spot_locating_cooldown""#,
    ]);
    step_ticks_at_once(session, DARK_TICKS);
    run(session, GLOWING);
    step_ticks_at_once(session, DARK_TICKS);
    run(session, SHOWN);
    run(session, &[
        // Within eight blocks of their owner, so they stay to breed rather than fly back to it.
        &format!(r#"summon friendsandfoes:glare -2.5 -59 4.5 {{InLove:600,Owner:{OPERATOR_UUID},Tags:["glare_lover"],Brain:{{memories:{{{GLARE_QUIET}}}}}}}"#),
        &format!(r#"summon friendsandfoes:glare -3.5 -59 4.5 {{InLove:600,Owner:{OPERATOR_UUID},Tags:["glare_lover"],Brain:{{memories:{{{GLARE_QUIET}}}}}}}"#),
    ]);
    step_ticks_at_once(session, GLARE_LOVE_TICKS);
    run(session, GLARE_LOVED);
}

const GOLEM_FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "tp @s 0.5 -60 0.5 0 0",
    "gamemode survival",
    "clear @s",
    "give @s minecraft:tuff 2",
    "give @s minecraft:blue_dye 2",
    "give @s minecraft:honeycomb",
    "give @s minecraft:iron_axe",
    "give @s minecraft:diamond",
    "tick freeze",
];
const TUFF: i16 = 0;
const BLUE_DYE: i16 = 1;
const GOLEM_HONEYCOMB: i16 = 2;
const GOLEM_AXE: i16 = 3;
const DIAMOND: i16 = 4;
const EMPTY_GOLEM_HAND: i16 = 5;
const GOLEM_SETTLE: Duration = Duration::from_millis(1500);
/// A carved pumpkin set on light blue wool on tuff, near enough for the player to have summoned it.
const BUILT_GOLEM: &[&str] = &["setblock 3 -60 3 minecraft:tuff", "setblock 3 -59 3 minecraft:light_blue_wool", "setblock 3 -58 3 minecraft:carved_pumpkin[facing=east]"];
const DESCRIBED_BUILT: &[&str] = &[
    "data get entity @e[type=friendsandfoes:tuff_golem,limit=1] Color",
    "data get entity @e[type=friendsandfoes:tuff_golem,limit=1] Rotation",
    "data get entity @e[type=friendsandfoes:tuff_golem,limit=1] Pos",
    "data get entity @e[type=friendsandfoes:tuff_golem,limit=1] yaw",
    "data get entity @e[type=friendsandfoes:tuff_golem,limit=1] Brain",
    "execute if block 3 -58 3 minecraft:air",
    "data merge entity @e[type=friendsandfoes:tuff_golem,limit=1] {NoAI:1b,Tags:[\"built\"]}",
];
/// A dispenser over red wool on tuff places its pumpkin there, which builds one more.
const DISPENSED_GOLEM: &[&str] = &[
    "setblock 8 -60 0 minecraft:tuff",
    "setblock 8 -59 0 minecraft:red_wool",
    r#"setblock 8 -57 0 minecraft:dispenser[facing=down]{Items:[{Slot:0b,id:"minecraft:carved_pumpkin",count:1}]}"#,
    "setblock 9 -57 0 minecraft:redstone_block",
];
const DISPENSE_TICKS: u64 = 6;
const DESCRIBED_DISPENSED: &[&str] = &[
    "data get entity @e[type=friendsandfoes:tuff_golem,tag=!built,limit=1] Color",
    "data get entity @e[type=friendsandfoes:tuff_golem,tag=!built,limit=1] Rotation",
    "data merge entity @e[type=friendsandfoes:tuff_golem,tag=!built,limit=1] {NoAI:1b,Tags:[\"dispensed\"]}",
];
/// Summoned by command, it faces a random quarter.
const SUMMONED_GOLEM: &[&str] = &["summon friendsandfoes:tuff_golem 0.5 -60 -4.5", "data merge entity @e[type=friendsandfoes:tuff_golem,tag=!built,tag=!dispensed,limit=1] {NoAI:1b,Tags:[\"summoned\"]}"];
const DESCRIBED_SUMMONED: &[&str] = &[
    "data get entity @e[tag=summoned,limit=1] Rotation",
    "data get entity @e[tag=summoned,limit=1] yaw",
    "data get entity @e[tag=summoned,limit=1] Brain",
];
const HANDLED: &str = r#"summon friendsandfoes:tuff_golem 1.5 -60 2.5 {Health:10f,NoAI:1b,Tags:["handled"]}"#;
const HANDLED_STATE: &[&str] = &[
    "data get entity @e[tag=handled,limit=1] Health",
    "data get entity @e[tag=handled,limit=1] Color",
    "data get entity @e[tag=handled,limit=1] IsGlued",
    "data get entity @e[tag=handled,limit=1] Pose",
    "data get entity @e[tag=handled,limit=1] equipment",
];
const TRANSITION_TICKS: u64 = 20;
/// Without a sleep cooldown, a golem at home falls asleep, if nothing nearby catches its eye; a blow wakes it.
const SLEEPER: &str = r#"summon friendsandfoes:tuff_golem 24.5 -60 24.5 {Tags:["sleeper"]}"#;
/// One away from home walks there, slides the rest of the way, turns to home's way and sleeps.
const WALKER: &str = r#"summon friendsandfoes:tuff_golem 30.5 -60 12.5 {Tags:["walker"],x:33.5d,y:-60.0d,z:12.5d,yaw:90.0f}"#;
/// F&F walks a golem to its home's block by `(int)` casts, so at a negative z it aims a block off, and turns between
/// that and home's way without ever settling to sleep.
const LOST_WALKER: &str = r#"summon friendsandfoes:tuff_golem 12.5 -60 -6.5 {Tags:["lost"],x:15.5d,y:-60.0d,z:-6.5d,yaw:90.0f}"#;
const HOME_TICKS: u64 = 120;
const AT_HOME: &[&str] = &[
    "data get entity @e[tag=sleeper,limit=1] Pose",
    "data get entity @e[tag=sleeper,limit=1] Pos",
    "data get entity @e[tag=walker,limit=1] Pose",
    "data get entity @e[tag=walker,limit=1] Pos",
    "data get entity @e[tag=walker,limit=1] Rotation",
    "data get entity @e[tag=lost,limit=1] Pose",
    "data get entity @e[tag=lost,limit=1] Pos",
    "data merge entity @e[tag=lost,limit=1] {NoAI:1b}",
];
/// A blow wakes the sleeping walker, and it waits five to seven minutes before it sleeps again.
const WOKEN: &[&str] = &["damage @e[tag=walker,limit=1] 1", "data get entity @e[tag=walker,limit=1] Pose"];
const WAKE_TICKS: u64 = 5;
const WOKE: &[&str] = &["data get entity @e[tag=walker,limit=1] Brain", "data merge entity @e[tag=sleeper,limit=1] {NoAI:1b}", "data merge entity @e[tag=walker,limit=1] {NoAI:1b}"];
/// F&F's `TemptGoalMixin`: a cow follows a golem holding wheat as it would a player.
const LURE: &[&str] = &[
    r#"summon friendsandfoes:tuff_golem 26.5 -60 -14.5 {NoAI:1b,Tags:["lure"],equipment:{mainhand:{id:"minecraft:wheat",count:1}}}"#,
    r#"summon minecraft:cow 20.5 -60 -14.5 {Tags:["tempted"]}"#,
];
const LURE_TICKS: u64 = 80;
const LURED: &[&str] = &["data get entity @e[tag=tempted,limit=1] Pos", "data merge entity @e[tag=tempted,limit=1] {NoAI:1b}", "data get entity @e[tag=lure,limit=1] Pose"];
/// Killed, it drops what it held.
const LURE_KILLED: &[&str] = &["kill @e[tag=lure]", "execute if entity @e[type=minecraft:item,nbt={Item:{id:\"minecraft:wheat\"}}]"];

pub fn compare_tuff_golems(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), TUFF_GOLEMS_GROUP, &[(OPERATOR, tuff_golems)])
}

fn tuff_golems(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    let golem = calcite_data::entity_type_id("friendsandfoes:tuff_golem").expect("the modpack has the tuff golem") as i32;
    // Golems and the cow walk through the steps' ends, where the two servers' trackers send their moves a tick apart.
    session.transcript.hidden_mover_kinds.push(golem);
    session.transcript.hidden_mover_kinds.push(calcite_data::entity_type_id("minecraft:cow").expect("vanilla has cows") as i32);
    session.transcript.attributes_last = true;
    run(session, GOLEM_FIELD);
    run(session, BUILT_GOLEM);
    run(session, DESCRIBED_BUILT);
    run(session, DISPENSED_GOLEM);
    step_ticks_at_once(session, DISPENSE_TICKS);
    run(session, DESCRIBED_DISPENSED);
    run(session, SUMMONED_GOLEM);
    run(session, DESCRIBED_SUMMONED);
    let handled = summon_kind(session, "friendsandfoes:tuff_golem", &[HANDLED]);
    for (what, slot) in [("mends it with tuff", TUFF), ("dyes it blue", BLUE_DYE), ("glues it", GOLEM_HONEYCOMB), ("scrapes it free", GOLEM_AXE), ("hands it a diamond", DIAMOND)] {
        session.step(what, &[select(slot), use_on(handled[0])], GOLEM_SETTLE);
        run(session, HANDLED_STATE);
    }
    session.step("asks for the diamond back while it raises it", &[select(EMPTY_GOLEM_HAND), use_on(handled[0])], GOLEM_SETTLE);
    run(session, HANDLED_STATE);
    step_ticks_at_once(session, TRANSITION_TICKS);
    session.step("asks for the diamond back", &[use_on(handled[0])], GOLEM_SETTLE);
    run(session, HANDLED_STATE);
    step_ticks_at_once(session, TRANSITION_TICKS);
    session.step("dyes it blue again, so it takes the dye", &[select(BLUE_DYE), use_on(handled[0])], GOLEM_SETTLE);
    run(session, HANDLED_STATE);
    run(session, &["kill @e[type=minecraft:item]"]);
    run(session, &[SLEEPER, WALKER, LOST_WALKER]);
    step_ticks_at_once(session, HOME_TICKS);
    run(session, AT_HOME);
    run(session, WOKEN);
    step_ticks_at_once(session, WAKE_TICKS);
    run(session, WOKE);
    run(session, LURE);
    step_ticks_at_once(session, LURE_TICKS);
    run(session, LURED);
    run(session, LURE_KILLED);
}

/// Players tick while the game is frozen, so a hurt player heals on the wall clock: not at all, here.
const BARNACLE_FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule natural_health_regeneration false",
    "difficulty normal",
    "tp @s 0.5 -60 0.5 0 0",
    "gamemode survival",
    "clear @s",
    "tick freeze",
];
/// An open glass tank of water eleven deep beside the player, seagrass on the floor of one corner. Filled strictly, so
/// no water is left waiting for a tick: the two servers save chunks eagerly on a wall-clock cooldown, and a chunk saved
/// between the water's placing and its first tick keeps the tick on disk.
const TANK: &[&str] = &[
    "fill -15 -64 -15 -1 -51 -1 minecraft:glass strict",
    "fill -14 -63 -14 -2 -52 -2 minecraft:water strict",
    "fill -14 -51 -14 -2 -51 -2 minecraft:air strict",
    "fill -14 -63 -14 -12 -63 -12 minecraft:seagrass strict",
];
/// Summoned plainly, it spawns as from a command; then it is looked over and killed by the player, for its tooth,
/// experience and F&F's advancement.
const SPAWNED_BARNACLE: &[&str] = &["summon friendsandfoes:barnacle -4.5 -58 -4.5"];
const DESCRIBED_BARNACLE: &[&str] = &[
    "execute as @e[type=friendsandfoes:barnacle,nbt=!{NoAI:1b}] run data merge entity @s {NoAI:1b,Tags:[\"described\"]}",
    "data get entity @e[tag=described,limit=1] Brain",
    "data get entity @e[tag=described,limit=1] Air",
    "data get entity @e[tag=described,limit=1] Health",
    "damage @e[tag=described,limit=1] 100 minecraft:player_attack by @s",
];
const DESCRIBED_TICKS: u64 = 30;
/// Summoned from data, it has no cooldown, so it looks for the seagrass at once, swims there and hides.
const BARNACLE_HIDER: &[&str] = &[r#"summon friendsandfoes:barnacle -4.5 -60 -4.5 {Tags:["hider"]}"#];
const HIDE_TICKS: u64 = 200;
const HID: &[&str] = &["data get entity @e[tag=hider,limit=1] Brain", "data get entity @e[tag=hider,limit=1] Pos", "data merge entity @e[tag=hider,limit=1] {NoAI:1b}"];
/// Waits a while before it looks for a place to hide, so the tests after are about what they test.
const NO_HIDING: &str = r#"Brain:{memories:{"friendsandfoes:barnacle_hiding_spot_locating_cooldown":{value:6000}}}"#;
/// An axolotl beside it, which it swims away from.
const FEARED_AXOLOTL: &[&str] = &[r#"summon minecraft:axolotl -6.5 -58 -9.5 {NoAI:1b,PersistenceRequired:1b,Tags:["feared"]}"#];
const AVOID_BARNACLE_TICKS: u64 = 80;
const AVOIDED_BARNACLE: &[&str] = &[
    "data get entity @e[tag=avoider,limit=1] Brain",
    "data get entity @e[tag=avoider,limit=1] Pos",
    "data merge entity @e[tag=avoider,limit=1] {NoAI:1b}",
    "kill @e[tag=feared]",
];
/// A cod in reach, which it hunts and bites, then leaves fish alone for two minutes.
const PREY_COD: &[&str] = &[r#"summon minecraft:cod -7.5 -60 -11.5 {NoAI:1b,PersistenceRequired:1b,Tags:["prey"]}"#];
const HUNT_TICKS: u64 = 100;
const HUNTED: &[&str] = &[
    "execute if entity @e[tag=prey]",
    "data get entity @e[tag=hunter,limit=1] Brain",
    "data merge entity @e[tag=hunter,limit=1] {NoAI:1b}",
];
/// The player in the water, which it grabs with its tentacle, bites and drags; a blow makes it let go, angry. Players
/// tick while the game is frozen, so the player breathes water, or drowns while the scene waits.
const SWIMMING_PLAYER: &[&str] = &["effect give @s minecraft:water_breathing infinite 0 true", "tp @s -3.5 -60 -7.5 90 0"];
const GRAB_TICKS: u64 = 70;
const GRABBED: &[&str] = &["data get entity @s Health", "data get entity @e[tag=grabber,limit=1] Brain", "damage @e[tag=grabber,limit=1] 1 minecraft:player_attack by @s"];
const LET_GO_TICKS: u64 = 5;
const LET_GO: &[&str] = &["data get entity @e[tag=grabber,limit=1] Brain", "data merge entity @e[tag=grabber,limit=1] {NoAI:1b}", "tp @s 0.5 -60 0.5 0 0", "effect give @s minecraft:instant_health 1 4"];
/// The player in a boat on the tank, which it grabs and squeezes instead.
const BOATING_PLAYER: &[&str] = &["summon minecraft:oak_boat -5.5 -51.5 -12.5 {Tags:[\"grabbed_boat\"]}", "ride @s mount @e[tag=grabbed_boat,limit=1]"];
const BOAT_GRAB_TICKS: u64 = 70;
const BOAT_GRABBED: &[&str] = &[
    "data get entity @e[tag=boater,limit=1] Brain",
    "data get entity @s Health",
    "ride @s dismount",
    "data merge entity @e[tag=boater,limit=1] {NoAI:1b}",
    "tp @s 0.5 -60 0.5 0 0",
];
/// On dry land it runs out of breath and drowns.
const DROWNER: &[&str] = &[r#"summon friendsandfoes:barnacle 6.5 -60 6.5 {Air:0s,Tags:["drowner"]}"#];
const DROWN_TICKS: u64 = 25;
const DROWNED_BARNACLE: &[&str] = &["data get entity @e[tag=drowner,limit=1] Air", "data get entity @e[tag=drowner,limit=1] Health", "data get entity @e[tag=drowner,limit=1] Pos"];

pub fn compare_barnacles(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), BARNACLES_GROUP, &[(OPERATOR, barnacles)])
}

fn barnacles(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    session.transcript.attributes_last = true;
    for kind in ["friendsandfoes:barnacle", "minecraft:cod", "minecraft:axolotl", "minecraft:oak_boat"] {
        session.transcript.hidden_mover_kinds.push(calcite_data::entity_type_id(kind).expect("the modpack has the mob") as i32);
    }
    run(session, BARNACLE_FIELD);
    run(session, TANK);
    summon_kind(session, "friendsandfoes:barnacle", SPAWNED_BARNACLE);
    run(session, DESCRIBED_BARNACLE);
    step_ticks_at_once(session, DESCRIBED_TICKS);
    run(session, &["kill @e[type=minecraft:item]", "kill @e[type=minecraft:experience_orb]"]);
    run(session, BARNACLE_HIDER);
    step_ticks_at_once(session, HIDE_TICKS);
    run(session, HID);
    run(session, FEARED_AXOLOTL);
    run(session, &[&format!(r#"summon friendsandfoes:barnacle -8.5 -58 -9.5 {{Tags:["avoider"],{NO_HIDING}}}"#)]);
    step_ticks_at_once(session, AVOID_BARNACLE_TICKS);
    run(session, AVOIDED_BARNACLE);
    run(session, PREY_COD);
    run(session, &[&format!(r#"summon friendsandfoes:barnacle -4.5 -60 -11.5 {{Tags:["hunter"],{NO_HIDING}}}"#)]);
    step_ticks_at_once(session, HUNT_TICKS);
    run(session, HUNTED);
    run(session, SWIMMING_PLAYER);
    run(session, &[&format!(r#"summon friendsandfoes:barnacle -6.5 -60 -7.5 {{Tags:["grabber"],Rotation:[-90f,0f],{NO_HIDING}}}"#)]);
    step_ticks_at_once(session, GRAB_TICKS);
    run(session, GRABBED);
    step_ticks_at_once(session, LET_GO_TICKS);
    run(session, LET_GO);
    run(session, BOATING_PLAYER);
    run(session, &[&format!(r#"summon friendsandfoes:barnacle -7.5 -55 -12.5 {{Tags:["boater"],Rotation:[-90f,0f],{NO_HIDING}}}"#)]);
    step_ticks_at_once(session, BOAT_GRAB_TICKS);
    run(session, BOAT_GRABBED);
    run(session, DROWNER);
    step_ticks_at_once(session, DROWN_TICKS);
    run(session, DROWNED_BARNACLE);
}

/// A creative player, whom an iceologer neither flees nor targets, so it goes for what each test puts before it.
const ICEOLOGER_FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule natural_health_regeneration false",
    "difficulty normal",
    "tp @s 0.5 -60 0.5 0 0",
    "gamemode creative",
    "clear @s",
    "tick freeze",
];
/// Summoned plainly, it spawns as from a command; then it is looked over and killed by the player, for its loot and
/// experience.
const SPAWNED_ICEOLOGER: &[&str] = &["summon friendsandfoes:iceologer 3.5 -60 3.5"];
const DESCRIBED_ICEOLOGER: &[&str] = &[
    "execute as @e[type=friendsandfoes:iceologer,nbt=!{NoAI:1b}] run data merge entity @s {NoAI:1b,Tags:[\"described\"]}",
    "data get entity @e[tag=described,limit=1] Health",
    "data get entity @e[tag=described,limit=1] SpellTicks",
    "data get entity @e[tag=described,limit=1] attributes",
    "damage @e[tag=described,limit=1] 100 minecraft:player_attack by @s",
];
const DESCRIBED_ICEOLOGER_TICKS: u64 = 30;
/// A villager that stands still, which the iceologer targets: it conjures an ice chunk over it, slows it, and the chunk
/// falls on it, hurting and freezing it.
const ICE_VICTIM: &[&str] = &[r#"summon minecraft:villager 8.5 -60 0.5 {NoAI:1b,PersistenceRequired:1b,Tags:["victim"]}"#];
const CASTER: &[&str] = &[r#"summon friendsandfoes:iceologer 0.5 -60 8.5 {PersistenceRequired:1b,Tags:["caster"]}"#];
const CONJURE_TICKS: u64 = 60;
const CONJURED: &[&str] = &[
    "data get entity @e[type=friendsandfoes:ice_chunk,limit=1] TicksUntilFall",
    "data get entity @e[type=friendsandfoes:ice_chunk,limit=1] IdleTicks",
    "data get entity @e[type=friendsandfoes:ice_chunk,limit=1] Pos",
    "data get entity @e[tag=victim,limit=1] TicksFrozen",
];
const ICE_FALL_TICKS: u64 = 140;
const ICE_FELL: &[&str] = &[
    "execute if entity @e[type=friendsandfoes:ice_chunk]",
    "data get entity @e[tag=victim,limit=1] Health",
    "data get entity @e[tag=victim,limit=1] TicksFrozen",
    "data merge entity @e[tag=caster,limit=1] {NoAI:1b}",
    "kill @e[tag=victim]",
    "kill @e[type=friendsandfoes:ice_chunk]",
];
/// An ice chunk from data, with no owner and no time to wait: it falls at once and hurts what it lands by with magic.
const OWNERLESS_CHUNK: &[&str] = &[
    r#"summon minecraft:villager 4.5 -60 -5.5 {NoAI:1b,PersistenceRequired:1b,Tags:["struck"]}"#,
    "summon friendsandfoes:ice_chunk 4.5 -57 -5.5 {TicksUntilFall:0}",
];
const OWNERLESS_TICKS: u64 = 20;
const OWNERLESS_FELL: &[&str] = &[
    "execute if entity @e[type=friendsandfoes:ice_chunk]",
    "data get entity @e[tag=struck,limit=1] Health",
    "data get entity @e[tag=struck,limit=1] TicksFrozen",
    "kill @e[tag=struck]",
];
/// The player in survival, in leather boots so no freezing touches it while it ticks on the wall clock: an iceologer
/// flees it and conjures a chunk over it, which shatters when the player turns creative.
const SURVIVING: &[&str] = &["gamemode survival", "item replace entity @s armor.feet with minecraft:leather_boots"];
const SHATTERER: &[&str] = &[r#"summon friendsandfoes:iceologer 0.5 -60 6.5 {PersistenceRequired:1b,Tags:["shatterer"]}"#];
const SHATTER_TICKS: u64 = 75;
const SHATTERING: &[&str] = &["execute if entity @e[type=friendsandfoes:ice_chunk]", "gamemode creative"];
const SHATTERED_TICKS: u64 = 5;
const SHATTERED: &[&str] = &[
    "execute if entity @e[type=friendsandfoes:ice_chunk]",
    "data get entity @s Health",
    "data get entity @e[tag=shatterer,limit=1] Pos",
    "data merge entity @e[tag=shatterer,limit=1] {NoAI:1b}",
];

pub fn compare_iceologers(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), ICEOLOGERS_GROUP, &[(OPERATOR, iceologers)])
}

fn iceologers(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    session.transcript.attributes_last = true;
    session.transcript.hidden_mover_kinds.push(calcite_data::entity_type_id("friendsandfoes:iceologer").expect("the modpack has the mob") as i32);
    run(session, ICEOLOGER_FIELD);
    summon_kind(session, "friendsandfoes:iceologer", SPAWNED_ICEOLOGER);
    run(session, DESCRIBED_ICEOLOGER);
    step_ticks_at_once(session, DESCRIBED_ICEOLOGER_TICKS);
    run(session, &["kill @e[type=minecraft:item]", "kill @e[type=minecraft:experience_orb]"]);
    run(session, ICE_VICTIM);
    run(session, CASTER);
    step_ticks_at_once(session, CONJURE_TICKS);
    run(session, CONJURED);
    step_ticks_at_once(session, ICE_FALL_TICKS);
    run(session, ICE_FELL);
    run(session, OWNERLESS_CHUNK);
    step_ticks_at_once(session, OWNERLESS_TICKS);
    run(session, OWNERLESS_FELL);
    run(session, SURVIVING);
    run(session, SHATTERER);
    step_ticks_at_once(session, SHATTER_TICKS);
    run(session, SHATTERING);
    step_ticks_at_once(session, SHATTERED_TICKS);
    run(session, SHATTERED);
}

/// A creative player, whom an illusioner doesn't target and whose blows make no illusions.
const ILLUSIONER_FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule natural_health_regeneration false",
    "difficulty normal",
    "tp @s 0.5 -60 0.5 0 0",
    "gamemode creative",
    "clear @s",
    "tick freeze",
];
/// Summoned plainly, it spawns with its bow; then it is looked over and killed by the player.
const SPAWNED_ILLUSIONER: &[&str] = &["summon friendsandfoes:illusioner 3.5 -60 3.5"];
const DESCRIBED_ILLUSIONER: &[&str] = &[
    "execute as @e[type=friendsandfoes:illusioner,nbt=!{NoAI:1b}] run data merge entity @s {NoAI:1b,Tags:[\"described\"]}",
    "data get entity @e[tag=described,limit=1] equipment",
    "data get entity @e[tag=described,limit=1] IsIllusion",
    "data get entity @e[tag=described,limit=1] attributes",
    "damage @e[tag=described,limit=1] 100 minecraft:player_attack by @s",
];
const DESCRIBED_ILLUSIONER_TICKS: u64 = 30;
/// A husk's blow makes it vanish into a ring of illusions; a blow on an illusion makes that one go; killed, its
/// illusions go with it.
const TRICKED: &[&str] = &[
    r#"summon minecraft:husk 0.5 -60 -6.5 {NoAI:1b,PersistenceRequired:1b,Tags:["foe"]}"#,
    r#"summon friendsandfoes:illusioner 0.5 -60 6.5 {PersistenceRequired:1b,Tags:["trickster"]}"#,
    "damage @e[tag=trickster,limit=1] 1 minecraft:mob_attack by @e[tag=foe,limit=1]",
];
const TRICK_TICKS: u64 = 5;
const TRICK_DONE: &[&str] = &[
    "execute if entity @e[type=friendsandfoes:illusioner,nbt={IsIllusion:1b}]",
    "data get entity @e[tag=trickster,limit=1] Pos",
    "data get entity @e[tag=trickster,limit=1] active_effects",
    "data get entity @e[tag=trickster,limit=1] TicksUntilCanCreateIllusions",
    "damage @e[type=friendsandfoes:illusioner,nbt={IsIllusion:1b},limit=1,sort=nearest] 1 minecraft:mob_attack by @e[tag=foe,limit=1]",
    "damage @e[type=friendsandfoes:illusioner,nbt={IsIllusion:1b},limit=1,sort=furthest] 5 minecraft:magic",
];
const UNMASKED_TICKS: u64 = 3;
const UNMASKED: &[&str] = &[
    "execute if entity @e[type=friendsandfoes:illusioner,nbt={IsIllusion:1b}]",
    "data get entity @e[tag=trickster,limit=1] Pos",
    "data get entity @e[type=friendsandfoes:illusioner,nbt={IsIllusion:1b},limit=1,sort=nearest] Rotation",
    "kill @e[tag=trickster]",
];
const ORPHANED_TICKS: u64 = 25;
const ORPHANED: &[&str] = &["execute if entity @e[type=friendsandfoes:illusioner]", "kill @e[tag=foe]"];
/// An illusion from data runs out of time.
const FADING: &[&str] = &[r#"summon friendsandfoes:illusioner 6.5 -60 0.5 {IsIllusion:1b,TicksUntilDespawn:5,Tags:["fading"]}"#];
const FADE_TICKS: u64 = 10;
const FADED: &[&str] = &["execute if entity @e[tag=fading]"];
/// On hard, it blinds a villager it targets and shoots at it.
const BLINDED: &[&str] = &[
    "difficulty hard",
    r#"summon minecraft:villager 10.5 -60 0.5 {NoAI:1b,PersistenceRequired:1b,Tags:["blinded"]}"#,
    r#"summon friendsandfoes:illusioner 0.5 -60 10.5 {PersistenceRequired:1b,Tags:["blinder"]}"#,
];
const BLIND_TICKS: u64 = 80;
const BLIND_DONE: &[&str] = &[
    "data get entity @e[tag=blinded,limit=1] active_effects",
    "data get entity @e[tag=blinded,limit=1] Health",
    "data merge entity @e[tag=blinder,limit=1] {NoAI:1b}",
    "kill @e[type=minecraft:arrow]",
];

pub fn compare_illusioners(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), ILLUSIONERS_GROUP, &[(OPERATOR, illusioners)])
}

fn illusioners(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    session.transcript.attributes_last = true;
    session.transcript.hidden_mover_kinds.push(calcite_data::entity_type_id("friendsandfoes:illusioner").expect("the modpack has the mob") as i32);
    run(session, ILLUSIONER_FIELD);
    summon_kind(session, "friendsandfoes:illusioner", SPAWNED_ILLUSIONER);
    run(session, DESCRIBED_ILLUSIONER);
    step_ticks_at_once(session, DESCRIBED_ILLUSIONER_TICKS);
    run(session, &["kill @e[type=minecraft:item]", "kill @e[type=minecraft:experience_orb]"]);
    run(session, TRICKED);
    step_ticks_at_once(session, TRICK_TICKS);
    run(session, TRICK_DONE);
    step_ticks_at_once(session, UNMASKED_TICKS);
    run(session, UNMASKED);
    step_ticks_at_once(session, ORPHANED_TICKS);
    run(session, ORPHANED);
    run(session, &["kill @e[type=minecraft:item]", "kill @e[type=minecraft:experience_orb]"]);
    run(session, FADING);
    step_ticks_at_once(session, FADE_TICKS);
    run(session, FADED);
    run(session, BLINDED);
    step_ticks_at_once(session, BLIND_TICKS);
    run(session, BLIND_DONE);
}

/// A survival player with an enchanted book, an enchanted sword, glass bottles and a book of a curse alone, whom a
/// mauler leaves alone.
const MAULER_FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule natural_health_regeneration false",
    "difficulty normal",
    "tp @s 0.5 -60 0.5 0 0",
    "gamemode survival",
    "clear @s",
    r#"item replace entity @s hotbar.0 with minecraft:enchanted_book[stored_enchantments={"minecraft:sharpness":5}]"#,
    r#"item replace entity @s hotbar.1 with minecraft:diamond_sword[enchantments={"minecraft:sharpness":3}]"#,
    "item replace entity @s hotbar.2 with minecraft:glass_bottle 64",
    r#"item replace entity @s hotbar.3 with minecraft:enchanted_book[stored_enchantments={"minecraft:binding_curse":1}]"#,
    "tick freeze",
];
const BOOK: i16 = 0;
const SWORD: i16 = 1;
const BOTTLES: i16 = 2;
const CURSED_BOOK: i16 = 3;
/// Summoned plainly, it spawns as from a command; then it is looked over and killed by the player.
const SPAWNED_MAULER: &[&str] = &["summon friendsandfoes:mauler 3.5 -60 3.5"];
const DESCRIBED_MAULER: &[&str] = &[
    "execute as @e[type=friendsandfoes:mauler,nbt=!{NoAI:1b}] run data merge entity @s {NoAI:1b,Tags:[\"described\"]}",
    "data get entity @e[tag=described,limit=1] Type",
    "damage @e[tag=described,limit=1] 100 minecraft:player_attack by @s",
];
const DESCRIBED_MAULER_TICKS: u64 = 30;
/// Fed a book and a sword while the player sneaks, it stores their experience and grows; then it fills bottles.
const FED_MAULER: &[&str] = &[r#"summon friendsandfoes:mauler 1.5 -60 1.5 {NoAI:1b,Tags:["fed"]}"#];
const FED: &[&str] = &[
    "data get entity @e[tag=fed,limit=1] StoredExperiencePoints",
    r#"data get entity @e[tag=fed,limit=1] attributes[{id:"minecraft:scale"}].base"#,
    r#"data get entity @e[tag=fed,limit=1] attributes[{id:"minecraft:max_health"}].base"#,
    r#"data get entity @e[tag=fed,limit=1] attributes[{id:"minecraft:attack_damage"}].base"#,
    "data get entity @e[tag=fed,limit=1] PersistenceRequired",
    "data get entity @s Inventory",
    "kill @e[tag=fed]",
];
/// With its wits about it, it hunts a chicken, angry while it does.
const MAULER_HUNT: &[&str] = &[
    r#"summon minecraft:chicken 6.5 -60 0.5 {NoAI:1b,PersistenceRequired:1b,Tags:["prey"]}"#,
    r#"summon friendsandfoes:mauler 0.5 -60 6.5 {PersistenceRequired:1b,Tags:["hunter"]}"#,
];
const MAULER_HUNT_TICKS: u64 = 100;
const MAULER_HUNTED: &[&str] = &[
    "execute if entity @e[tag=prey]",
    "data get entity @e[tag=hunter,limit=1] anger_end_time",
    "data get entity @e[tag=hunter,limit=1] Pos",
    "data merge entity @e[tag=hunter,limit=1] {NoAI:1b}",
    "kill @e[type=minecraft:item]",
    "kill @e[type=minecraft:experience_orb]",
];
/// Loaded burrowed, it stays down its time (every other tick), invulnerable, and comes up.
const BURROWER: &[&str] = &[r#"summon friendsandfoes:mauler 6.5 -60 6.5 {IsBurrowedDown:1b,BurrowedDownTicks:20,Invulnerable:1b,PersistenceRequired:1b,Tags:["burrower"]}"#];
const BURROW_TICKS: u64 = 50;
const BURROWED: &[&str] = &[
    "data get entity @e[tag=burrower,limit=1] IsBurrowedDown",
    "data get entity @e[tag=burrower,limit=1] Invulnerable",
    "data get entity @e[tag=burrower,limit=1] TicksUntilNextBurrowingDown",
    "data merge entity @e[tag=burrower,limit=1] {NoAI:1b}",
];
/// Burrowed, a husk's blow brings it up, hurt.
const DIGGER: &[&str] = &[
    r#"summon minecraft:husk -6.5 -60 0.5 {NoAI:1b,PersistenceRequired:1b,Tags:["foe"]}"#,
    r#"summon friendsandfoes:mauler -3.5 -60 0.5 {IsBurrowedDown:1b,BurrowedDownTicks:600,Invulnerable:1b,PersistenceRequired:1b,Tags:["digger"]}"#,
];
const DIGGER_TICKS: u64 = 4;
const DUG: &[&str] = &["damage @e[tag=digger,limit=1] 1 minecraft:mob_attack by @e[tag=foe,limit=1]"];
const DUG_TICKS: u64 = 20;
const DUG_OUT: &[&str] = &[
    "data get entity @e[tag=digger,limit=1] IsBurrowedDown",
    "data get entity @e[tag=digger,limit=1] Health",
    "data get entity @e[tag=foe,limit=1] Health",
    "data merge entity @e[tag=digger,limit=1] {NoAI:1b}",
];
/// A chicken and a rabbit beside a mauler that stands up flee it (`ChickenEntityMixin`, `RabbitEntityMixin`).
const PREY_FLEES: &[&str] = &[
    r#"summon friendsandfoes:mauler 0.5 -60 -10.5 {NoAI:1b,PersistenceRequired:1b,Tags:["scarer"]}"#,
    r#"summon minecraft:chicken 2.5 -60 -10.5 {PersistenceRequired:1b,Tags:["scared"]}"#,
    r#"summon minecraft:rabbit -1.5 -60 -10.5 {PersistenceRequired:1b,Tags:["scared"]}"#,
];
const FLEE_TICKS: u64 = 40;
const FLED: &[&str] = &[
    "data get entity @e[type=minecraft:chicken,tag=scared,limit=1] Pos",
    "data get entity @e[type=minecraft:rabbit,tag=scared,limit=1] Pos",
    "kill @e[tag=scared]",
    "kill @e[tag=scarer]",
];
/// Their anger names the others by uuid, which the two servers draw apart: gone before the world is saved.
const MAULERS_GONE: &[&str] = &["kill @e[type=friendsandfoes:mauler]", "kill @e[tag=foe]", "kill @e[type=minecraft:item]", "kill @e[type=minecraft:experience_orb]"];

pub fn compare_maulers(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), MAULERS_GROUP, &[(OPERATOR, maulers)])
}

fn maulers(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    session.transcript.attributes_last = true;
    let mauler = calcite_data::entity_type_id("friendsandfoes:mauler").expect("the modpack has the mob");
    session.transcript.hidden_mover_kinds.push(mauler as i32);
    for kind in ["minecraft:chicken", "minecraft:rabbit"] {
        session.transcript.hidden_mover_kinds.push(calcite_data::entity_type_id(kind).expect("vanilla has the mob") as i32);
    }
    // Its first wait before burrowing is drawn before the agent seeds its random: unseeded on Fabric.
    let wait = calcite_data::entity_data_layout(mauler).iter().position(|slot| slot.owner == "MaulerEntity" && slot.field == "TICKS_UNTIL_NEXT_BURROWING_DOWN");
    session.transcript.dropped_data.push(wait.expect("the mauler has its wait in its entity data") as u8);
    // Its anger ends at a game time, which the two servers don't share.
    let anger_end = calcite_data::entity_data_layout(mauler).iter().position(|slot| slot.owner == "MaulerEntity" && slot.field == "ANGER_END_TIME");
    session.transcript.masked_data = Some(anger_end.expect("the mauler keeps its anger's end in its entity data") as u8);
    run(session, MAULER_FIELD);
    summon_kind(session, "friendsandfoes:mauler", SPAWNED_MAULER);
    run(session, DESCRIBED_MAULER);
    step_ticks_at_once(session, DESCRIBED_MAULER_TICKS);
    run(session, &["kill @e[type=minecraft:item]", "kill @e[type=minecraft:experience_orb]"]);
    let fed = summon_kind(session, "friendsandfoes:mauler", FED_MAULER)[0];
    session.step("feeds the book", &[select(BOOK), super::boats::use_on(fed, true)], MOOBLOOM_SETTLE);
    session.step("feeds the sword", &[select(SWORD), super::boats::use_on(fed, true)], MOOBLOOM_SETTLE);
    session.step("feeds the curse", &[select(CURSED_BOOK), super::boats::use_on(fed, true)], MOOBLOOM_SETTLE);
    session.step("fills bottles", &[select(BOTTLES), super::boats::use_on(fed, false)], MOOBLOOM_SETTLE);
    run(session, FED);
    run(session, MAULER_HUNT);
    step_ticks_at_once(session, MAULER_HUNT_TICKS);
    run(session, MAULER_HUNTED);
    run(session, BURROWER);
    step_ticks_at_once(session, BURROW_TICKS);
    run(session, BURROWED);
    run(session, DIGGER);
    step_ticks_at_once(session, DIGGER_TICKS);
    run(session, DUG);
    step_ticks_at_once(session, DUG_TICKS);
    run(session, DUG_OUT);
    run(session, PREY_FLEES);
    step_ticks_at_once(session, FLEE_TICKS);
    run(session, FLED);
    run(session, MAULERS_GONE);
    step_ticks_at_once(session, DESCRIBED_MAULER_TICKS);
    run(session, &["kill @e[type=minecraft:item]", "kill @e[type=minecraft:experience_orb]"]);
}

/// A creative player, whom a wildfire may not attack; a husk is what it fights.
const WILDFIRE_FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule natural_health_regeneration false",
    "difficulty normal",
    "tp @s 0.5 -60 0.5 0 0",
    "gamemode creative",
    "clear @s",
    "tick freeze",
];
/// Summoned plainly; a heavy blow from the player only breaks a shield; killed, it drops its loot and experience.
const SPAWNED_WILDFIRE: &[&str] = &["summon friendsandfoes:wildfire 3.5 -60 3.5"];
const DESCRIBED_WILDFIRE: &[&str] = &[
    "execute as @e[type=friendsandfoes:wildfire,nbt=!{NoAI:1b}] run data merge entity @s {NoAI:1b,Tags:[\"described\"]}",
    "data get entity @e[tag=described,limit=1] ActiveShieldsCount",
    "damage @e[tag=described,limit=1] 100 minecraft:player_attack by @s",
    "data get entity @e[tag=described,limit=1] ActiveShieldsCount",
    "data get entity @e[tag=described,limit=1] Health",
    "kill @e[tag=described]",
];
const DESCRIBED_WILDFIRE_TICKS: u64 = 30;
/// Loaded with two shields and a shield about to grow back.
const REGROWING: &[&str] = &[r#"summon friendsandfoes:wildfire 6.5 -60 0.5 {NoAI:1b,ActiveShieldsCount:2,TicksUntilShieldRegeneration:5,Tags:["regrowing"]}"#];
const REGROW_TICKS: u64 = 10;
const REGROWN: &[&str] = &[
    "data get entity @e[tag=regrowing,limit=1] ActiveShieldsCount",
    "data get entity @e[tag=regrowing,limit=1] TicksUntilShieldRegeneration",
    "kill @e[tag=regrowing]",
];
/// A husk's blow sets it fighting the husk: it summons blazes and fires its shield debris.
const FIGHT: &[&str] = &[
    r#"summon minecraft:husk -8.5 -60 0.5 {NoAI:1b,PersistenceRequired:1b,Tags:["foe"]}"#,
    r#"summon friendsandfoes:wildfire 0.5 -60 8.5 {PersistenceRequired:1b,Tags:["fiery"]}"#,
    "damage @e[tag=fiery,limit=1] 1 minecraft:mob_attack by @e[tag=foe,limit=1]",
];
const FIGHT_TICKS: u64 = 60;
const FOUGHT: &[&str] = &[
    "data get entity @e[tag=fiery,limit=1] SummonedBlazesCount",
    "data get entity @e[tag=fiery,limit=1] ActiveShieldsCount",
    "execute if entity @e[type=minecraft:blaze]",
    "data get entity @e[tag=foe,limit=1] Health",
    "data merge entity @e[tag=fiery,limit=1] {NoAI:1b}",
    "execute as @e[type=minecraft:blaze] run data merge entity @s {NoAI:1b}",
    "kill @e[type=minecraft:small_fireball]",
];
/// A snowball hits an unshielded wildfire for 3 (`SnowballEntityMixin`).
const SNOWBALLED: &[&str] = &[
    r#"summon friendsandfoes:wildfire 10.5 -60 10.5 {NoAI:1b,ActiveShieldsCount:0,TicksUntilShieldRegeneration:6000,Tags:["snowballed"]}"#,
    "summon minecraft:snowball 10.5 -55 10.5 {Motion:[0.0d,-0.5d,0.0d]}",
];
const SNOWBALL_TICKS: u64 = 15;
const SNOWBALL_HIT: &[&str] = &["data get entity @e[tag=snowballed,limit=1] Health", "kill @e[tag=snowballed]"];
/// Its blazes killed, it may summon again.
const BLAZES_KILLED: &[&str] = &["kill @e[type=minecraft:blaze]"];
const BLAZES_GONE_TICKS: u64 = 25;
const WILDFIRES_GONE: &[&str] = &[
    "data get entity @e[tag=fiery,limit=1] SummonedBlazesCount",
    "kill @e[type=friendsandfoes:wildfire]",
    "kill @e[tag=foe]",
    "fill -20 -60 -20 20 -55 20 minecraft:air replace minecraft:fire",
];

pub fn compare_wildfires(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), WILDFIRES_GROUP, &[(OPERATOR, wildfires)])
}

fn wildfires(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    session.transcript.attributes_last = true;
    session.transcript.hidden_mover_kinds.push(calcite_data::entity_type_id("friendsandfoes:wildfire").expect("the modpack has the mob") as i32);
    session.transcript.hidden_mover_kinds.push(calcite_data::entity_type_id("minecraft:blaze").expect("vanilla has blazes") as i32);
    run(session, WILDFIRE_FIELD);
    summon_kind(session, "friendsandfoes:wildfire", SPAWNED_WILDFIRE);
    run(session, DESCRIBED_WILDFIRE);
    step_ticks_at_once(session, DESCRIBED_WILDFIRE_TICKS);
    run(session, &["kill @e[type=minecraft:item]", "kill @e[type=minecraft:experience_orb]"]);
    run(session, REGROWING);
    step_ticks_at_once(session, REGROW_TICKS);
    run(session, REGROWN);
    run(session, SNOWBALLED);
    step_ticks_at_once(session, SNOWBALL_TICKS);
    run(session, SNOWBALL_HIT);
    run(session, FIGHT);
    step_ticks_at_once(session, FIGHT_TICKS);
    run(session, FOUGHT);
    run(session, BLAZES_KILLED);
    step_ticks_at_once(session, BLAZES_GONE_TICKS);
    run(session, WILDFIRES_GONE);
    step_ticks_at_once(session, BLAZES_GONE_TICKS);
    run(session, &["kill @e[type=minecraft:item]", "kill @e[type=minecraft:experience_orb]"]);
}

/// A survival player at nine health with a totem of freezing in hand; health doesn't come back on the wall clock.
const TOTEM_FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule natural_health_regeneration false",
    "difficulty normal",
    "tp @s 0.5 -60 0.5 0 0",
    "gamemode survival",
    "clear @s",
    "effect clear @s",
    "item replace entity @s hotbar.0 with friendsandfoes:totem_of_freezing",
    "tick freeze",
    r#"summon minecraft:husk 4.5 -60 0.5 {NoAI:1b,PersistenceRequired:1b,Tags:["near"]}"#,
    r#"summon minecraft:husk 20.5 -60 0.5 {NoAI:1b,PersistenceRequired:1b,Tags:["far"]}"#,
    "damage @s 11 minecraft:generic",
];
/// Hurt by the husk, the totem freezes those near and speeds the player up.
const FROZEN_BY_TOTEM: &[&str] = &[
    "damage @s 1 minecraft:mob_attack by @e[tag=near,limit=1]",
    "data get entity @e[tag=near,limit=1] TicksFrozen",
    "data get entity @e[tag=near,limit=1] active_effects",
    "data get entity @e[tag=far,limit=1] TicksFrozen",
    "data get entity @s SelectedItem",
    "effect clear @s",
    "kill @e[type=minecraft:husk]",
];

/// At night, with a totem of illusion in hand and a zombie after them, the player is hurt by it: nine copies of them
/// appear in a ring, the zombie is blinded and set on the copies, and the player hides at one of them, invisible.
const ILLUSION_TOTEM: &[&str] = &[
    "time set midnight",
    "item replace entity @s hotbar.0 with friendsandfoes:totem_of_illusion",
    r#"summon minecraft:zombie 10.5 -60 0.5 {PersistenceRequired:1b,Tags:["chaser"]}"#,
];
const CHASE_TICKS: u64 = 10;
const ILLUSIONED: &[&str] = &[
    "damage @s 1 minecraft:mob_attack by @e[tag=chaser,limit=1]",
    "execute if entity @e[type=minecraft:mannequin]",
    "data get entity @s Pos",
    "data get entity @e[tag=chaser,limit=1] active_effects",
    "data get entity @e[type=minecraft:mannequin,limit=1,sort=nearest] FriendsAndFoesTicksUntilDespawn",
    "effect clear @s",
];
const ILLUSION_TICKS: u64 = 5;
const ILLUSION_STRUCK: &[&str] = &[
    "damage @e[type=minecraft:mannequin,limit=1,sort=furthest] 1 minecraft:generic",
    "execute if entity @e[type=minecraft:mannequin]",
    "data merge entity @e[tag=chaser,limit=1] {NoAI:1b}",
    "kill @e[type=minecraft:mannequin]",
    "execute if entity @e[type=minecraft:mannequin]",
    "kill @e[tag=chaser]",
];

/// Two zombies that cannot walk, pushed along the stone, far from the player: the one gliding slides as on ice.
const GLIDING: &[&str] = &[
    r#"summon minecraft:zombie 40.5 -60 0.5 {PersistenceRequired:1b,OnGround:1b,Motion:[0.4d,0.0d,0.0d],Tags:["glider"],attributes:[{id:"minecraft:movement_speed",base:0.0d}],active_effects:[{id:"friendsandfoes:glide",amplifier:1b,duration:400}]}"#,
    r#"summon minecraft:zombie 40.5 -60 4.5 {PersistenceRequired:1b,OnGround:1b,Motion:[0.4d,0.0d,0.0d],Tags:["walker"],attributes:[{id:"minecraft:movement_speed",base:0.0d}]}"#,
];
const GLIDE_TICKS: u64 = 4;
const GLIDED: &[&str] = &[
    "data get entity @e[tag=glider,limit=1] Pos",
    "data get entity @e[tag=walker,limit=1] Pos",
    "data get entity @e[tag=glider,limit=1] Motion",
    "kill @e[type=minecraft:zombie]",
];

/// Reach widens the player's block interaction range by the config's amount for each level.
const REACHING: &[&str] = &[
    "effect give @s friendsandfoes:reach 30 1",
    r#"data get entity @s attributes[{id:"minecraft:block_interaction_range"}]"#,
    "effect clear @s",
    r#"data get entity @s attributes[{id:"minecraft:block_interaction_range"}]"#,
];
/// A one-tier beacon takes reach as its power through its menu (`registerBeaconEffects`), then gives it. Each step is
/// one beacon pulse (80 ticks), as in the vanilla beacon group, as the two servers' game times differ.
const REACH_BEACON_AT: [i32; 3] = [2, -60, 0];
const REACH_BEACON: &[&str] = &[
    "tp @s 0.5 -60 0.5 -90 0",
    "fill 1 -61 -1 3 -61 1 minecraft:iron_block",
    "setblock 2 -60 0 minecraft:beacon",
    "clear @s",
    "item replace entity @s inventory.0 with minecraft:iron_ingot",
];
const BEACON_PULSE: u64 = 80;
const REACHED: &[&str] = &[
    "data get block 2 -60 0 primary_effect",
    "data get entity @s active_effects[0].id",
    "data get entity @s active_effects[0].ambient",
    r#"data get entity @s attributes[{id:"minecraft:block_interaction_range"}]"#,
    "effect clear @s",
    "setblock 2 -60 0 minecraft:air",
];

fn reach_beacon(session: &mut Session) {
    use super::clicks::{click, container_clicks};
    use calcite_protocol::play::ClickInput::QuickMove;
    run(session, REACH_BEACON);
    step_ticks_at_once(session, BEACON_PULSE);
    let hand = Sequence::default();
    session.step("opens the beacon", &[hand.click(MAIN_HAND, REACH_BEACON_AT, Direction::West, [0.0, 0.5, 0.5])], STEP);
    container_clicks(session, &[click("shifts the iron into the payment slot", 1, 0, QuickMove, &[], "")]);
    let reach = calcite_data::entry_id("minecraft:mob_effect", "friendsandfoes:reach").expect("the modpack has reach") as i32;
    session.step("powers the beacon with reach", &[play::set_beacon(Some(reach), None)], STEP);
    let container = session.transcript.container;
    session.step("closes the beacon", &[play::container_close(container)], STEP);
    step_ticks_at_once(session, BEACON_PULSE);
    run(session, REACHED);
}

pub fn compare_totems(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), TOTEMS_GROUP, &[(OPERATOR, totems)])
}

fn totems(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    session.transcript.attributes_last = true;
    session.transcript.hidden_mover_kinds.push(calcite_data::entity_type_id("minecraft:zombie").expect("vanilla has zombies") as i32);
    run(session, TOTEM_FIELD);
    run(session, FROZEN_BY_TOTEM);
    step_ticks_at_once(session, 25);
    run(session, ILLUSION_TOTEM);
    step_ticks_at_once(session, CHASE_TICKS);
    run(session, ILLUSIONED);
    step_ticks_at_once(session, ILLUSION_TICKS);
    run(session, ILLUSION_STRUCK);
    step_ticks_at_once(session, 25);
    run(session, GLIDING);
    step_ticks_at_once(session, GLIDE_TICKS);
    run(session, GLIDED);
    step_ticks_at_once(session, 25);
    run(session, REACHING);
    reach_beacon(session);
    run(session, &["kill @e[type=minecraft:item]", "kill @e[type=minecraft:experience_orb]"]);
}

/// A zombie horse trap beside the player, an old one far off that runs out, and an untrapped zombie horse.
const ZOMBIE_TRAP_FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "difficulty normal",
    "time set noon",
    "tp @s 0.5 -60 0.5 0 0",
    "gamemode survival",
    "tick freeze",
    r#"summon minecraft:zombie_horse 40.5 -60 0.5 {ZombieTrap:1b,ZombieTrapTime:17998,PersistenceRequired:1b,Tags:["old_trap"]}"#,
    r#"summon minecraft:zombie_horse 40.5 -60 8.5 {Tags:["plain"]}"#,
    "data get entity @e[tag=plain,limit=1] ZombieTrap",
    "data get entity @e[tag=plain,limit=1] ZombieTrapTime",
    r#"summon minecraft:zombie_horse 6.5 -60 0.5 {ZombieTrap:1b,Tags:["trap"]}"#,
    "data get entity @e[tag=trap,limit=1] ZombieTrap",
];
const SPRING_TICKS: u64 = 4;
/// Sprung: lightning, the trap's horse tame with a zombie on it, three more horsemen, and the player's advancement;
/// the old trap is gone, persistent as it was.
const ZOMBIE_TRAP_SPRUNG: &[&str] = &[
    "data get entity @e[tag=trap,limit=1] ZombieTrap",
    "data get entity @e[tag=trap,limit=1] Tame",
    "execute if entity @e[type=minecraft:zombie_horse]",
    "execute if entity @e[type=minecraft:zombie]",
    "execute if entity @e[type=minecraft:zombie_horse,nbt={Tame:1b,PersistenceRequired:1b}]",
    "execute if entity @e[type=minecraft:zombie,nbt={PersistenceRequired:1b,IsBaby:0b}]",
    "data get entity @e[type=minecraft:zombie,limit=1,sort=nearest] equipment.mainhand.id",
    "data get entity @e[type=minecraft:zombie,limit=1,sort=nearest] equipment.head.id",
    "execute if entity @e[tag=old_trap]",
    "advancement revoke @s only friendsandfoes:adventure/activate_zombie_horse_trap",
    // Dying zombies still slide and step; their step sounds can fall a tick apart.
    "execute as @e[type=minecraft:zombie] run data merge entity @s {NoAI:1b,Silent:1b}",
    "item replace entity @e[type=minecraft:zombie] weapon.mainhand with minecraft:air",
    "item replace entity @e[type=minecraft:zombie] armor.head with minecraft:air",
    "kill @e[type=minecraft:zombie]",
    // The horses are still pushed apart; dying, they would step on.
    "execute as @e[type=minecraft:zombie_horse] run data merge entity @s {NoAI:1b,Motion:[0.0d,0.0d,0.0d]}",
    "kill @e[type=minecraft:zombie_horse]",
];
/// In a thunderstorm, F&F rolls for its trap after each chunk's tick: the wheat grows by the level's random after it.
const THUNDERSTORM: &[&str] = &[
    "kill @e[type=minecraft:item]",
    "kill @e[type=minecraft:experience_orb]",
    "fill -6 -61 -6 -2 -61 -2 minecraft:farmland",
    "fill -6 -60 -6 -2 -60 -2 minecraft:wheat",
    "gamerule random_tick_speed 100",
    "weather thunder",
];
/// Thunder builds by 0.01 a tick and is a thunderstorm past 0.9.
const STORM_TICKS: u64 = 150;
const STORM_OVER: &[&str] = &["weather clear", "gamerule random_tick_speed 0", "fill -6 -60 -6 -2 -60 -2 minecraft:air"];

pub fn compare_zombie_horses(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), ZOMBIE_HORSES_GROUP, &[(OPERATOR, zombie_horses)])
}

fn zombie_horses(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    for kind in ["minecraft:zombie", "minecraft:zombie_horse"] {
        session.transcript.hidden_mover_kinds.push(calcite_data::entity_type_id(kind).expect("vanilla has the kind") as i32);
    }
    run(session, ZOMBIE_TRAP_FIELD);
    // A trap zombie's gear is enchanted by its random, often twice, and a stack's enchantments go out in Java's hash
    // order; the gear is checked by item id instead.
    session.transcript.mask_equipment = true;
    step_ticks_at_once(session, SPRING_TICKS);
    run(session, ZOMBIE_TRAP_SPRUNG);
    step_ticks_at_once(session, 25);
    session.transcript.mask_equipment = false;
    run(session, THUNDERSTORM);
    step_ticks_at_once(session, STORM_TICKS);
    run(session, STORM_OVER);
    step_ticks_at_once(session, 5);
    run(session, &["kill @e[type=minecraft:item]", "kill @e[type=minecraft:experience_orb]"]);
}

/// In working hours, a beekeeper beside its full hive: it harvests the hive as shears would, and offers its first
/// trades.
const BEEKEEPER_FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "tp @s 0.5 -60 0.5 -90 0",
    "gamemode creative",
    "time set 3000",
    "tick freeze",
    "setblock 4 -60 4 minecraft:beehive[facing=north,honey_level=5]",
    "setblock 4 -60 -4 minecraft:spruce_planks",
];
const BEEKEEPER: &[&str] = &[
    r#"summon minecraft:villager 4.5 -60 2.5 {PersistenceRequired:1b,VillagerData:{type:"minecraft:plains",profession:"friendsandfoes:beekeeper",level:1},Brain:{memories:{"minecraft:job_site":{value:{pos:[I;4,-60,4],dimension:"minecraft:overworld"}}}},Tags:["beekeeper"]}"#,
];
/// `WorkAtPoi` looks again at most every 300 game ticks.
const WORK_TICKS: u64 = 400;
const HARVESTED: &[&str] = &[
    "execute if block 4 -60 4 minecraft:beehive[honey_level=0]",
    "execute if entity @e[type=minecraft:item]",
    "data get entity @e[type=minecraft:item,limit=1] Item.id",
    "data get entity @e[tag=beekeeper,limit=1] VillagerData.profession",
];
/// A hero of the village gets the beekeeper's gift (F&F's own table: honeycomb, a honey bottle or a glass bottle)
/// after 600 looks, and picks it up.
const HERO: &[&str] = &["kill @e[type=minecraft:item]", "clear @s", "gamemode survival", "effect give @s minecraft:hero_of_the_village 120 0 true"];
/// Stepped in two, as the harness waits for at most about 400 stepped ticks.
const GIFT_TICKS: u64 = 350;
const GIFT_STEPS: usize = 3;
const GIFTED: &[&str] = &[
    "clear @s minecraft:honey_bottle 0",
    "clear @s minecraft:honeycomb 0",
    "clear @s minecraft:glass_bottle 0",
    "clear @s",
    "effect clear @s",
    "gamemode creative",
];
const BEEKEEPER_GONE: &[&str] = &["kill @e[type=minecraft:villager]", "kill @e[type=minecraft:item]", "setblock 4 -60 4 minecraft:air"];

pub fn compare_beekeepers(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), BEEKEEPERS_GROUP, &[(OPERATOR, beekeepers)])
}

fn beekeepers(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    session.transcript.hidden_mover_kinds.push(calcite_data::entity_type_id("minecraft:villager").expect("vanilla has villagers") as i32);
    run(session, BEEKEEPER_FIELD);
    let spawned = summon_kind(session, "minecraft:villager", BEEKEEPER);
    step_ticks_at_once(session, WORK_TICKS);
    run(session, HARVESTED);
    session.step("opens a beekeeper's trades", &[use_on(spawned[0])], CRAB_SETTLE);
    let container = session.transcript.container;
    session.step("closes the trades", &[play::container_close(container)], STEP);
    run(session, HERO);
    for _ in 0..GIFT_STEPS {
        step_ticks_at_once(session, GIFT_TICKS);
    }
    run(session, GIFTED);
    run(session, BEEKEEPER_GONE);
    step_ticks_at_once(session, 25);
}

/// The config this group's servers read: copper buttons, the acacia beehive and the beekeeper turned off.
const CONFIG: &str = r#"{
  "enableCopperButtons": false,
  "enableAcaciaBeehive": false,
  "enableBeekeeperVillagerProfession": false
}
"#;

/// The illusioner swap group's config: F&F's own spawns in plains (mooblooms, rascals) off, so that only the datapack's
/// vanilla illusioners spawn there.
const SWAP_CONFIG: &str = r#"{
  "enableMoobloomSpawn": false,
  "enableRascalSpawn": false
}
"#;

/// Writes the group's F&F config where both servers read it, before they start.
pub fn configure(group: &str, dir: &std::path::Path) {
    let text = match group {
        CONFIG_GROUP => CONFIG,
        ILLUSIONER_SWAP_GROUP => SWAP_CONFIG,
        _ => return,
    };
    let config = dir.join("config");
    std::fs::create_dir_all(&config).expect("the run folder takes a config folder");
    std::fs::write(config.join("friendsandfoes.json"), text).expect("the run folder takes F&F's config");
}

/// The recipes the config turns off are gone; the rest are there.
const DISABLED_RECIPES: &[&str] = &[
    "recipe give @s friendsandfoes:copper_button",
    "recipe give @s friendsandfoes:waxed_copper_button_from_honeycomb",
    "recipe give @s friendsandfoes:acacia_beehive",
    "recipe give @s friendsandfoes:birch_beehive",
    "recipe take @s friendsandfoes:birch_beehive",
];
/// With the profession off, a beekeeper's beehive is no job site of its: it forgets it, loses the profession, and
/// harvests nothing.
const DISABLED_BEEKEEPER: &[&str] = &[
    "gamerule random_tick_speed 0",
    "tp @s 0.5 -60 0.5 -90 0",
    "gamemode creative",
    "time set 3000",
    "tick freeze",
    "setblock 4 -60 4 minecraft:beehive[facing=north,honey_level=5]",
    r#"summon minecraft:villager 4.5 -60 2.5 {PersistenceRequired:1b,VillagerData:{type:"minecraft:plains",profession:"friendsandfoes:beekeeper",level:1},Brain:{memories:{"minecraft:job_site":{value:{pos:[I;4,-60,4],dimension:"minecraft:overworld"}}}},Tags:["beekeeper"]}"#,
];
const UNEMPLOYED: &[&str] = &[
    "execute if block 4 -60 4 minecraft:beehive[honey_level=5]",
    "data get entity @e[tag=beekeeper,limit=1] VillagerData.profession",
    "kill @e[type=minecraft:villager]",
    "setblock 4 -60 4 minecraft:air",
];

pub fn compare_config(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), CONFIG_GROUP, &[(OPERATOR, configured)])
}

/// Two copper ingots one over the other in the inventory's grid make two copper buttons, if the recipe is there.
const COPPER_FOR_BUTTONS: &[&str] = &["gamemode survival", "clear @s", "item replace entity @s inventory.0 with minecraft:copper_ingot 2"];
const GRID_CLEARED: &[&str] = &["clear @s", "gamemode creative"];

fn configured(session: &mut Session) {
    use calcite_protocol::play::ClickInput::Pickup;
    use super::clicks::{click, clicks};
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    session.transcript.hidden_mover_kinds.push(calcite_data::entity_type_id("minecraft:villager").expect("vanilla has villagers") as i32);
    run(session, COPPER_FOR_BUTTONS);
    clicks(
        session,
        &[
            click("pick up the copper", 9, 0, Pickup, &[], ""),
            click("one copper top left", 1, 1, Pickup, &[], ""),
            click("one copper bottom left", 3, 1, Pickup, &[], ""),
            click("take from the result slot", 0, 0, Pickup, &[], ""),
            click("copper back from the top", 1, 0, Pickup, &[], ""),
            click("copper back to the inventory", 9, 0, Pickup, &[], ""),
            click("copper back from the bottom", 3, 0, Pickup, &[], ""),
            click("copper back to the inventory again", 9, 0, Pickup, &[], ""),
        ],
    );
    run(session, GRID_CLEARED);
    run(session, DISABLED_RECIPES);
    run(session, DISABLED_BEEKEEPER);
    step_ticks_at_once(session, WORK_TICKS);
    run(session, UNEMPLOYED);
    step_ticks_at_once(session, 25);
}

/// At night, with mob spawning on and a datapack whose plains spawn only vanilla illusioners, each one that would spawn
/// naturally is F&F's instead (`SpawnHelperMixin`).
/// `spawnEnemies` follows the difficulty and `spawn_monsters`, not `spawn_mobs`: mobs go on before the difficulty is set.
const SWAP_NIGHT: &[&str] = &[
    "gamerule random_tick_speed 0",
    "tp @s 0.5 -60 0.5 0 0",
    "gamemode creative",
    "time set midnight",
    "tick freeze",
    "gamerule spawn_mobs true",
    "difficulty normal",
];
const SWAP_TICKS: u64 = 200;
const SWAP_SETTLE: Duration = Duration::from_secs(3);
const SWAPPED: &[&str] = &[
    "gamerule spawn_mobs false",
    "execute if entity @e[type=minecraft:illusioner]",
    "execute if entity @e[type=friendsandfoes:illusioner]",
    "data get entity @e[type=friendsandfoes:illusioner,limit=1,sort=nearest] equipment.mainhand.id",
    // After 200 ticks of spawning and illusioner AI the level random has drawn differently somewhere unseen: the
    // illusioners' arrow rolls would differ. The swap is what this checks, so they die without loot.
    "gamerule mob_drops false",
    "kill @e[type=friendsandfoes:illusioner]",
    "gamerule mob_drops true",
    "kill @e[type=minecraft:illusioner]",
];

pub fn compare_illusioner_swap(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), ILLUSIONER_SWAP_GROUP, &[(OPERATOR, illusioner_swap)])
}

fn illusioner_swap(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    for kind in ["minecraft:illusioner", "friendsandfoes:illusioner"] {
        session.transcript.hidden_mover_kinds.push(calcite_data::entity_type_id(kind).expect("the modpack has the kind") as i32);
    }
    // Natural spawning goes by the chunks around the player that are ready; under load they may still be coming in.
    session.step("lets the chunks settle", &[play::client_tick_end()], SWAP_SETTLE);
    run(session, SWAP_NIGHT);
    step_ticks_at_once(session, SWAP_TICKS);
    run(session, SWAPPED);
    step_ticks_at_once(session, 25);
    run(session, &["kill @e[type=minecraft:item]", "kill @e[type=minecraft:experience_orb]"]);
}
