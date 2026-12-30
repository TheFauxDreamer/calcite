//! What the Aether's gear does, against the modpack's Fabric server (see `fabric.rs`).
//!
//! `aether-gear`: every sword at a husk, tools and swords the Aether thinks less of, whole sets of armor in falls, fire
//! and water, the Phoenix bow, the Shield of Repulsion, stripping golden oak, what the cold biomes forbid, the Sun
//! Altar, the two effects, and water beside quicksoil on magma.
//!
//! `aether-worn`: accessories on armor stands and mobs, by hand and by dispenser, saved, dropped and at work; what else
//! dispensers do with the Aether's items; piglins that see golden gloves.
//!
//! `aether-wearers`: common mobs with their wits, first left to come to rest, then given the mods' gear or another size.

use std::net::SocketAddr;

use calcite_data::Direction;
use calcite_protocol::play::{self, ItemAction, MovePlayer};

use super::aether_bosses::forget_bars;
use super::aether::{MOB_SETTLE, leave_nothing, payload, summon, sweep};
use super::commands::{run, step_ticks_at_once};
use super::interaction::{MAIN_HAND, Sequence, select, single};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const GEAR_GROUP: &str = "aether-gear";
pub const WORN_GROUP: &str = "aether-worn";
pub const WEARERS_GROUP: &str = "aether-wearers";
const FACE: [f32; 3] = [0.5, 1.0, 0.5];
const AHEAD: [f32; 2] = [0.0, 0.0];
const FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule natural_health_regeneration false",
    "gamerule mob_drops false",
    "gamerule fire_spread_radius_around_player 0",
    "gamerule block_drops false",
    "tp @s 0.5 -60 0.5 0 0",
    "gamemode survival",
    "clear @s",
    "fill -8 -61 -8 12 -61 12 minecraft:stone",
    "tick freeze",
];
const FOE_HEALTH: &[&str] = &["data get entity @e[tag=foe,limit=1] Health", "data get entity @e[tag=foe,limit=1] Motion", "data get entity @s Health"];
/// One by one, as which comes first is luck.
const INEBRIATED: &str = r#"data get entity @e[tag=foe,limit=1] active_effects[{id:"aether:inebriation"}]"#;
const REMEDIED: &str = r#"data get entity @e[tag=foe,limit=1] active_effects[{id:"aether:remedy"}]"#;
const ACCESSORIES: &str = r#"data get entity @s "fabric:attachments"."aether:accessories""#;
/// Each weapon, at which foe.
const BLOWS: [(&str, &str); 17] = [
    ("aether:skyroot_sword", "minecraft:husk"),
    ("aether:zanite_sword[damage=200]", "minecraft:husk"),
    ("aether:gravitite_sword", "minecraft:husk"),
    ("aether:gravitite_sword", "aether:slider"),
    ("aether:valkyrie_lance", "minecraft:husk"),
    ("aether:vampire_blade", "minecraft:husk"),
    ("aether:holy_sword", "minecraft:husk"),
    ("aether:holy_sword[enchantments={smite:3}]", "minecraft:husk"),
    ("aether:holy_sword", "minecraft:cow"),
    ("aether:pig_slayer", "minecraft:pig"),
    ("aether:pig_slayer", "minecraft:cow"),
    ("aether:flaming_sword", "minecraft:cow"),
    ("aether:flaming_sword[enchantments={fire_aspect:2}]", "minecraft:cow"),
    ("minecraft:diamond_sword", "aether:cockatrice"),
    ("minecraft:wooden_sword", "aether:cockatrice"),
    ("aether:zanite_sword", "aether:cockatrice"),
    ("minecraft:diamond_sword", "minecraft:husk"),
];

pub fn compare_gear(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), GEAR_GROUP, &[(OPERATOR, gear), (OPERATOR, altar), (OPERATOR, altar_refused)])
}

pub fn compare_worn(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), WORN_GROUP, &[(OPERATOR, worn)])
}

fn hold(session: &mut Session, item: &str) {
    run(session, &[&format!("item replace entity @s weapon.mainhand with {item}")]);
}

fn set_up(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    session.transcript.scattered_particles = true;
    session.transcript.attributes_last = true;
    session.transcript.mask_mob_heads = true;
    // How many orbs and which way they fly too.
    session.transcript.scattered_kinds.push(calcite_data::entity_type_id("minecraft:experience_orb").expect("there are orbs") as i32);
    hide_flights(session);
    run(session, FIELD);
    session.step("holds the first slot", &[select(0)], MOB_SETTLE);
}

fn gear(session: &mut Session) {
    set_up(session);
    let hand = Sequence::default();
    blows(session);
    count_ids(session);
    armor(session, &hand);
    count_ids(session);
    shooting(session, &hand);
    count_ids(session);
    stripping(session, &hand);
    count_ids(session);
    cauldrons(session, &hand);
    count_ids(session);
    effects(session);
    count_ids(session);
    hardening(session);
    count_ids(session);
    banned(session, &hand);
    count_ids(session);
    reborn(session, &hand);
}

/// Shows how many entities there have been, those too that nobody saw.
fn count_ids(session: &mut Session) {
    let next = summon(session, STAND, &[&format!("summon {STAND} 0.5 -60 6.5 {{UUID:[I;1,2,8,9]}}"), &format!("kill @e[type={STAND}]")]);
    session.transcript.packets.push(format!("next id {next:?}"));
}

/// What of a player's outlives them: the accessories if the inventory does, but no remedy. A blow of their own shows.
fn reborn(session: &mut Session, hand: &Sequence) {
    // The own blow would push them in a random direction.
    run(session, &["spawnpoint @s 0 -60 0"]);
    for keeps in [true, false] {
        run(session, &[&format!("gamerule keep_inventory {keeps}")]);
        hold(session, "aether:golden_ring");
        session.step("puts on a golden ring", &[hand.use_item(MAIN_HAND, AHEAD)], MOB_SETTLE);
        run(session, &["effect give @s aether:remedy 100", "attribute @s minecraft:knockback_resistance base set 1", "damage @s 1 minecraft:player_attack by @s"]);
        session.step("is seen again", &[], std::time::Duration::from_secs(7));
        session.step("dies", &[play::chat_command("kill @s")], std::time::Duration::from_secs(3));
        session.defer_teleports();
        session.step("respawns", &[play::client_command(PERFORM_RESPAWN)], std::time::Duration::from_secs(2));
        session.confirm_teleport();
        session.step("has arrived", &[], std::time::Duration::from_secs(2));
        session.transcript.confirm_teleports = true;
        run(session, &[ACCESSORIES, r#"data get entity @s "fabric:attachments"."aether:aether_player".remedy_start_duration"#, "tp @s 0.5 -60 0.5 0 0"]);
        sweep(session);
    }
    undress(session);
}

const PERFORM_RESPAWN: i32 = 0;

fn blows(session: &mut Session) {
    for (weapon, kind) in BLOWS {
        let foes = summon(session, kind, &[&format!(
            r#"summon {kind} 0.5 -60 2.5 {{NoAI:1b,Silent:1b,OnGround:1b,PersistenceRequired:1b,UUID:[I;1,2,8,1],Tags:["foe"],attributes:[{{id:"minecraft:max_health",base:200.0d}},{{id:"minecraft:armor",base:0.0d}},{{id:"minecraft:knockback_resistance",base:1.0d}}],Health:200f}}"#
        )]);
        let [foe] = foes[..] else {
            return session.transcript.note(format!("one {kind} was to be summoned, not {foes:?}"));
        };
        run(session, &["damage @s 4 minecraft:generic"]);
        hold(session, weapon);
        // A blow struck before the arm is ready is weaker by how long that took.
        session.step("readies the arm", &[], MOB_SETTLE);
        let strike = [play::attack(foe), super::sight::punch()];
        session.step(&format!("strikes a {kind} with {weapon}"), &strike, MOB_SETTLE);
        run(session, FOE_HEALTH);
        run(session, &["data get entity @e[tag=foe,limit=1] Fire", "data get entity @s SelectedItem", "effect give @s minecraft:instant_health 1 5", "tp @e[tag=foe] 0.5 -300 0.5", "kill @e[tag=foe]"]);
        step_ticks_at_once(session, 25);
    }
    forget_bars(session);
    sweep(session);
}

const PIECES: [(&str, &str); 4] = [("head", "helmet"), ("chest", "chestplate"), ("legs", "leggings"), ("feet", "boots")];

/// Puts on a whole set, its gloves last.
fn dress(session: &mut Session, hand: &Sequence, set: &str) {
    for (slot, piece) in PIECES {
        run(session, &[&format!("item replace entity @s armor.{slot} with aether:{set}_{piece}")]);
    }
    hold(session, &format!("aether:{set}_gloves"));
    unburdened(session, &format!("puts on {set} gloves"), &hand.use_item(MAIN_HAND, AHEAD));
}

/// A step for whoever may stand in the Phoenix set's flames, which come every tick, so it is never quiet.
fn unburdened(session: &mut Session, label: &str, packet: &[u8]) {
    let start = session.transcript.packets.len();
    session.step_for(label, &[packet.to_vec()], MOB_SETTLE);
    let shown = session.transcript.packets.split_off(start);
    session.transcript.packets.extend(shown.into_iter().filter(|entry| !entry.starts_with("scattered particles")));
}

fn burning(session: &mut Session, commands: &[&str]) {
    for command in commands {
        unburdened(session, &format!("/{command}"), &play::chat_command(command));
    }
}

fn undress(session: &mut Session) {
    run(session, &["gamemode creative"]);
    session.step("clears the accessories", &[payload("aether:clear_accessories", &[])], MOB_SETTLE);
    run(session, &["gamemode survival", "clear @s", "effect clear @s"]);
    run(session, &["effect give @s minecraft:instant_health 1 5"]);
}

fn fall(session: &mut Session, label: &str) {
    run(session, &["tp @s 0.5 -50 0.5 0 0"]);
    for (y, on_ground) in [(-52.0, false), (-55.0, false), (-58.0, false), (-60.0, true)] {
        let moved = MovePlayer { position: Some([0.5, y, 0.5]), rotation: None, on_ground, horizontal_collision: false };
        session.step(&format!("{label}: at {y}"), &[play::move_player(&moved), play::client_tick_end()], std::time::Duration::from_millis(300));
    }
    run(session, &["data get entity @s Health", "tp @s 0.5 -60 0.5 0 0"]);
}

fn armor(session: &mut Session, hand: &Sequence) {
    fall(session, "falls bare");
    run(session, &["effect give @s minecraft:instant_health 1 5", "item replace entity @s armor.feet with aether:sentry_boots"]);
    fall(session, "falls in Sentry boots");
    undress(session);
    for set in ["gravitite", "valkyrie"] {
        dress(session, hand, set);
        run(session, &[ACCESSORIES]);
        fall(session, &format!("falls in {set}"));
        run(session, &[r#"data get entity @s equipment"#]);
        undress(session);
    }
    dress(session, hand, "phoenix");
    burning(session, &["damage @s 3 minecraft:in_fire", "damage @s 3 minecraft:lava", "data get entity @s Health", "damage @s 3 minecraft:generic", "data get entity @s Health", "data get entity @s equipment", "gamemode creative"]);
    unburdened(session, "clears the Phoenix gloves", &payload("aether:clear_accessories", &[]));
    undress(session);
    for (slot, piece) in PIECES {
        run(session, &[&format!("item replace entity @s armor.{slot} with aether:zanite_{piece}[damage=100]")]);
    }
    run(session, &["attribute @s minecraft:armor get", "attribute @s minecraft:armor_toughness get"]);
    undress(session);
    run(session, &["setblock 2 -61 0 minecraft:magma_block"]);
    burn_soles(session, "steps on magma");
    hold(session, "aether:ice_ring");
    session.step("puts on an ice ring", &[hand.use_item(MAIN_HAND, AHEAD)], MOB_SETTLE);
    burn_soles(session, "steps on magma with an ice ring");
    run(session, &["data get entity @s Health", "setblock 1 -61 0 minecraft:water"]);
    session.step("freezes the water", &[], MOB_SETTLE);
    run(session, &["execute if block 1 -61 0 minecraft:ice", ACCESSORIES, "fill 1 -61 0 2 -61 0 minecraft:stone"]);
    undress(session);
}

/// Onto the magma and back at once: whoever stays on it is burnt again and again.
fn burn_soles(session: &mut Session, label: &str) {
    let walk = [1.5, 2.5, 1.5, 0.5].map(|x| {
        let moved = MovePlayer { position: Some([x, -60.0, 0.5]), rotation: None, on_ground: true, horizontal_collision: false };
        [play::move_player(&moved), play::client_tick_end()]
    });
    session.step(label, &walk.concat(), MOB_SETTLE);
    run(session, &["data get entity @s Health"]);
}

const SHOTS: [&str; 6] = ["minecraft:arrow", "minecraft:snowball", "aether:zephyr_snowball", "aether:golden_dart", "minecraft:trident", "minecraft:wither_skull"];

/// How a shot turns once it is deflected is luck, and which ticks of a flight are shown goes by the wall clock.
fn hide_flights(session: &mut Session) {
    for kind in SHOTS.iter().chain(&["aether:floating_block"]) {
        session.transcript.hidden_mover_kinds.push(calcite_data::entity_type_id(kind).expect("there are such entities") as i32);
    }
}

fn shooting(session: &mut Session, hand: &Sequence) {
    let arrow = calcite_data::entity_type_id("minecraft:arrow").expect("there are arrows") as i32;
    session.transcript.scattered_kinds.push(arrow);
    run(session, &["item replace entity @s hotbar.1 with minecraft:arrow 4"]);
    hold(session, "aether:phoenix_bow");
    session.step("draws the Phoenix bow", &[hand.use_item(MAIN_HAND, [0.0, -80.0])], MOB_SETTLE);
    session.step("shoots it", &[single(ItemAction::ReleaseUseItem)], MOB_SETTLE);
    run(session, &["data get entity @e[type=arrow,limit=1] weapon", r#"data get entity @e[type=arrow,limit=1] "fabric:attachments""#, "data get entity @e[type=arrow,limit=1] Fire", "data get entity @e[type=arrow,limit=1] damage", "data get entity @s Inventory", "kill @e[type=arrow]"]);
    undress(session);
    hold(session, "aether:shield_of_repulsion");
    session.step("puts on the Shield of Repulsion", &[hand.use_item(MAIN_HAND, AHEAD)], MOB_SETTLE);
    for shot in SHOTS {
        run(session, &[&format!(r#"summon {shot} 0.5 -59.0 3.5 {{Tags:["shot"],Motion:[0.0d,0.0d,-1.0d],NoGravity:1b}}"#)]);
        for ticks in [2, 1, 2] {
            step_ticks_at_once(session, ticks);
            run(session, &["data get entity @e[tag=shot,limit=1] Pos", "data get entity @e[tag=shot,limit=1] Motion"]);
        }
        run(session, &["data get entity @s Health", ACCESSORIES, "kill @e[tag=shot]"]);
    }
    undress(session);
}

fn stripping(session: &mut Session, hand: &Sequence) {
    for (axe, log) in [("aether:gravitite_axe", "golden_oak_log"), ("minecraft:iron_axe", "golden_oak_wood"), ("aether:zanite_axe", "skyroot_log")] {
        run(session, &[&format!("setblock 0 -60 2 aether:{log}")]);
        hold(session, axe);
        session.step(&format!("strips {log} with {axe}"), &[hand.click(MAIN_HAND, [0, -60, 2], Direction::Up, FACE)], MOB_SETTLE);
        run(session, &["execute if block 0 -60 2 #aether:skyroot_logs", "execute if entity @e[type=item,nbt={Item:{id:\"aether:golden_amber\"}}]", "data get entity @s SelectedItem", "setblock 0 -60 2 minecraft:air", "kill @e[type=aether:floating_block]"]);
        sweep(session);
    }
    run(session, &["clear @s"]);
}

fn cauldrons(session: &mut Session, hand: &Sequence) {
    for (cauldron, item) in [
        ("cauldron", "aether:skyroot_water_bucket"),
        ("lava_cauldron", "aether:skyroot_powder_snow_bucket"),
        ("water_cauldron[level=3]", "aether:skyroot_bucket 3"),
        ("water_cauldron[level=2]", "aether:skyroot_bucket"),
        ("powder_snow_cauldron[level=3]", "aether:skyroot_bucket"),
        ("lava_cauldron", "aether:skyroot_bucket"),
        ("water_cauldron[level=2]", "aether:red_cape"),
        ("water_cauldron[level=1]", "aether:yellow_cape"),
        ("cauldron", "aether:blue_cape"),
        ("water_cauldron[level=2]", "aether:leather_gloves[dyed_color=255]"),
    ] {
        run(session, &[&format!("setblock 0 -60 2 minecraft:{cauldron}")]);
        hold(session, item);
        session.step(&format!("uses {item} on {cauldron}"), &[hand.click(MAIN_HAND, [0, -60, 2], Direction::Up, FACE)], MOB_SETTLE);
        run(session, &["data get entity @s Inventory", "clear @s"]);
        undress(session);
    }
    run(session, &["setblock 0 -60 2 minecraft:stone", "gamemode creative"]);
    for item in ["aether:cloud_staff", "aether:valkyrie_lance", "aether:skyroot_sword", "minecraft:air"] {
        hold(session, item);
        session.step(&format!("breaks a block in creative with {item}"), &[hand.start([0, -60, 2])], MOB_SETTLE);
        run(session, &["execute if block 0 -60 2 minecraft:stone", "setblock 0 -60 2 minecraft:stone"]);
    }
    run(session, &["gamemode survival", "setblock 0 -60 2 minecraft:air"]);
}

/// The stagger is luck, so whoever has it is out of the player's sight.
fn effects(session: &mut Session) {
    run(session, &["forceload add 384 -16 431 31"]);
    for (index, kind) in ["minecraft:husk", "minecraft:pig", "aether:aechor_plant", "aether:cockatrice", "aether:sun_spirit"].iter().enumerate() {
        run(session, &[
            &format!(r#"summon {kind} 400.5 -60 {}.5 {{NoAI:1b,Silent:1b,OnGround:1b,PersistenceRequired:1b,UUID:[I;1,2,9,{index}],Tags:["foe"],Health:10f}}"#, index * 3),
            "effect give @e[tag=foe,limit=1] aether:inebriation 10",
        ]);
        for ticks in [49, 1, 60] {
            step_ticks_at_once(session, ticks);
            run(session, &[FOE_HEALTH[0], INEBRIATED, REMEDIED]);
        }
        run(session, &["effect give @e[tag=foe,limit=1] aether:remedy 5", "effect give @e[tag=foe,limit=1] aether:inebriation 10", INEBRIATED, REMEDIED]);
        step_ticks_at_once(session, 110);
        run(session, &[FOE_HEALTH[0], INEBRIATED, REMEDIED, "kill @e[tag=foe]"]);
        step_ticks_at_once(session, 25);
    }
    run(session, &["forceload remove 384 -16 431 31", "effect give @s aether:remedy 30", "effect give @s aether:inebriation 10", "effect clear @s"]);
}

fn hardening(session: &mut Session) {
    run(session, &["setblock 4 -61 4 aether:quicksoil", "setblock 5 -60 4 minecraft:magma_block", "setblock 4 -60 4 minecraft:water"]);
    step_ticks_at_once(session, 10);
    run(session, &["execute if block 4 -60 4 aether:holystone", "fill 0 -60 0 8 -60 8 minecraft:air", "fill 0 -61 0 8 -61 8 minecraft:stone"]);
}

/// In a cold biome, torches, fire and beds.
fn banned(session: &mut Session, hand: &Sequence) {
    run(session, &["fillbiome -8 -64 -8 12 -48 12 aether:skyroot_meadow"]);
    for item in ["minecraft:torch 2", "minecraft:flint_and_steel", "minecraft:fire_charge 2", "minecraft:lantern", "minecraft:soul_torch", "minecraft:lava_bucket", "aether:ambrosium_torch"] {
        hold(session, item);
        session.step(&format!("tries {item} in the cold"), &[hand.click(MAIN_HAND, [0, -61, 2], Direction::Up, FACE)], MOB_SETTLE);
        run(session, &["execute if block 0 -60 2 minecraft:air", "data get entity @s SelectedItem", "fill 0 -60 2 0 -60 3 minecraft:air"]);
    }
    hold(session, "minecraft:air");
    session.step("tries with an empty hand", &[hand.click(MAIN_HAND, [0, -61, 2], Direction::Up, FACE)], MOB_SETTLE);
    run(session, &["fill -2 -61 1 2 -58 5 minecraft:bedrock", "fill 0 -60 2 0 -60 3 minecraft:air", "fill 0 -61 2 0 -61 3 minecraft:smooth_stone_slab"]);
    for bed in ["aether:skyroot_bed", "minecraft:red_bed"] {
        run(session, &["time set night", &format!("setblock 0 -60 2 {bed}[facing=south,part=foot] strict"), &format!("setblock 0 -60 3 {bed}[facing=south,part=head] strict")]);
        session.step(&format!("tries to sleep in a {bed}"), &[hand.click(MAIN_HAND, [0, -60, 2], Direction::Up, FACE)], MOB_SETTLE);
        run(session, &["execute if block 0 -60 2 minecraft:air", "execute if block 0 -60 3 minecraft:air", "data get entity @s Health", "tp @s 0.5 -60 0.5 0 0"]);
    }
    run(session, &["time set noon", "fill -2 -60 1 2 -58 5 minecraft:air", "fill -2 -61 1 2 -61 5 minecraft:stone", "fillbiome -8 -64 -8 12 -48 12 minecraft:plains", "effect give @s minecraft:instant_health 1 5"]);
}

fn altar_moves(day_time: u8) -> Vec<u8> {
    // `update_sun_altar`: a day time below 128, and how fast time runs.
    payload("aether:update_sun_altar", &[&[day_time][..], &24000_i32.to_be_bytes()].concat())
}

/// How the day's altar asks who may touch it: whoever owns the server may, which the group's settings make the player.
fn altar(session: &mut Session) {
    let hand = Sequence::default();
    set_up(session);
    run(session, &["setblock 0 -60 2 aether:sun_altar"]);
    session.step("has no power in the Overworld", &[hand.click(MAIN_HAND, [0, -60, 2], Direction::Up, FACE)], MOB_SETTLE);
    run(session, &["setblock 0 -60 2 minecraft:air", "gamemode creative"]);
    session.step("arrives in the Aether", &[play::chat_command("execute in aether:the_aether run tp @s 8.5 3 8.5 0 0")], std::time::Duration::from_secs(3));
    let there = |command: &str| format!("execute in aether:the_aether run {command}");
    run(session, &[
        &there("fill 4 1 4 12 1 12 minecraft:stone"),
        &there("tp @s 8.5 2 8.5 0 0"),
        &there(r#"setblock 8 2 10 aether:sun_altar{CustomName:"Noon"}"#),
        &there("aether eternal_day set true"),
    ]);
    session.step("can't yet command the day", &[hand.click(MAIN_HAND, [8, 2, 10], Direction::Up, FACE)], MOB_SETTLE);
    run(session, &[&there("aether eternal_day set false")]);
    session.step("opens the altar", &[hand.click(MAIN_HAND, [8, 2, 10], Direction::Up, FACE)], MOB_SETTLE);
    session.step("moves the sun", &[altar_moves(100)], MOB_SETTLE);
    run(session, &[&there("aether time query daytime"), &there("setblock 8 2 10 minecraft:air"), &there("setblock 8 2 10 aether:sun_altar")]);
    session.step("opens an unnamed altar", &[hand.click(MAIN_HAND, [8, 2, 10], Direction::Up, FACE)], MOB_SETTLE);
    run(session, &["aether sun_altar_whitelist on"]);
    session.step("an owner may still move the sun", &[altar_moves(90)], MOB_SETTLE);
    run(session, &[&there("aether time query daytime")]);
    keep_the_middle(session);
}

/// The Aether's chunks list their blocks in an order that depends on when their neighbours were decorated. The saved
/// worlds are compared block by block instead.
fn keep_the_middle(session: &mut Session) {
    session.transcript.chunks.retain(|&position, _| position == (0, 0));
}

/// A session of its own: so many commands would have whoever is no operator thrown out for spam.
fn altar_refused(session: &mut Session) {
    let hand = Sequence::default();
    session.transcript.confirm_teleports = true;
    run(session, &["deop Operator"]);
    session.step("may not touch it", &[hand.click(MAIN_HAND, [8, 2, 10], Direction::Up, FACE)], MOB_SETTLE);
    session.step("may not move the sun", &[altar_moves(50)], MOB_SETTLE);
    keep_the_middle(session);
}

const SEEN_ON: &str = r#"data get entity @e[tag=foe,limit=1] "fabric:attachments""#;

fn worn(session: &mut Session) {
    set_up(session);
    dressing(session);
    dispensed_onto(session);
    lost(session);
    at_work(session);
    dispensed(session);
    onlookers(session);
    leave_nothing(session, &["kill @e[tag=foe]"]);
    run(session, &["clear @s", "gamerule block_drops true"]);
}

fn use_at(target: i32, location: [f64; 3]) -> Vec<u8> {
    play::interact(&play::InteractRequest { entity: target, hand: 0, location, secondary: false })
}

const STAND: &str = "minecraft:armor_stand";
/// How high up a stand each thing is, and what to put there.
const HUNG: [(&str, [f64; 3]); 4] = [("iron_gloves", [0.3, 0.9, 0.0]), ("iron_pendant", [0.0, 1.4, 0.0]), ("red_cape", [0.0, 1.2, 0.0]), ("shield_of_repulsion", [0.0, 1.05, 0.0])];

fn dressing(session: &mut Session) {
    for small in ["", "Small:1b,"] {
        let stands = summon(session, STAND, &[&format!(r#"summon {STAND} 0.5 -60 2.5 {{{small}UUID:[I;1,2,10,1],Tags:["foe"]}}"#)]);
        let [stand] = stands[..] else {
            return session.transcript.note(format!("one stand was to be summoned, not {stands:?}"));
        };
        let scale = if small.is_empty() { 1.0 } else { 0.5 };
        let at = |place: [f64; 3]| place.map(|axis| axis * scale);
        for (item, place) in HUNG {
            hold(session, &format!("aether:{item}"));
            session.step(&format!("hangs {item} on the stand"), &[use_at(stand, at(place))], MOB_SETTLE);
        }
        for item in ["golden_ring", "invisibility_cloak", "golden_gloves"] {
            hold(session, &format!("aether:{item}"));
            session.step(&format!("holds {item} to the stand"), &[use_at(stand, at([0.0, 0.5, 0.0]))], MOB_SETTLE);
            run(session, &["data get entity @s SelectedItem"]);
        }
        step_ticks_at_once(session, 2);
        run(session, &[SEEN_ON, "data get entity @e[tag=foe,limit=1] ShowArms"]);
        hold(session, "minecraft:air");
        for (item, place) in HUNG {
            session.step(&format!("takes {item} off the stand"), &[use_at(stand, at(place))], MOB_SETTLE);
            run(session, &["data get entity @s SelectedItem"]);
            hold(session, "minecraft:air");
        }
        step_ticks_at_once(session, 2);
        run(session, &[SEEN_ON, "gamemode creative"]);
        for _ in 0..2 {
            hold(session, "aether:blue_cape");
            session.step("hangs a cape in creative", &[use_at(stand, at([0.0, 1.2, 0.0]))], MOB_SETTLE);
            run(session, &["data get entity @s SelectedItem"]);
        }
        run(session, &["gamemode survival", "kill @e[tag=foe]"]);
        step_ticks_at_once(session, 25);
    }
    sweep(session);
}

/// A dispenser at the stand's or the mob's feet, facing it, sets off once.
fn dispense(session: &mut Session, items: &str) {
    run(session, &[&format!("setblock 2 -60 2 minecraft:dispenser[facing=west]{{Items:[{items}]}}"), "setblock 3 -60 2 minecraft:redstone_block"]);
    step_ticks_at_once(session, 6);
    run(session, &["data get block 2 -60 2 Items", "setblock 3 -60 2 minecraft:air", "setblock 2 -60 2 minecraft:air"]);
}

fn dispensed_onto(session: &mut Session) {
    for (kind, extra) in [(STAND, ""), ("minecraft:husk", "NoAI:1b,"), ("minecraft:zombified_piglin", "NoAI:1b,"), ("minecraft:pig", "NoAI:1b,")] {
        run(session, &[&format!(r#"summon {kind} 1.5 -60 2.5 {{{extra}Silent:1b,UUID:[I;1,2,10,2],Tags:["foe"]}}"#)]);
        for item in ["zanite_gloves", "golden_pendant", "agility_cape", "iron_ring", "invisibility_cloak", "diamond_gloves"] {
            dispense(session, &format!(r#"{{Slot:0b,id:"aether:{item}",count:2}}"#));
            run(session, &[SEEN_ON]);
            sweep(session);
        }
        run(session, &["data get entity @e[tag=foe,limit=1] ShowArms", "data get entity @e[tag=foe,limit=1] Invisible", "data get entity @e[tag=foe,limit=1] PersistenceRequired", "kill @e[tag=foe]"]);
        step_ticks_at_once(session, 25);
        sweep(session);
    }
}

fn lost(session: &mut Session) {
    run(session, &["gamerule mob_drops true"]);
    let gloved = r#""fabric:attachments":{"aether:mob_accessory":{drop_chances:{gloves_slot:2.0f,pendant_slot:0.0f}}}"#;
    for (tag, picks) in [("sure", true), ("plain", false)] {
        run(session, &[
            &format!(r#"summon minecraft:husk 1.5 -60 6.5 {{NoAI:1b,Silent:1b,CanPickUpLoot:{}b,DeathLootTable:"minecraft:empty",UUID:[I;1,2,10,3],Tags:["foe","{tag}"],{gloved}}}"#, u8::from(picks)),
            r#"summon minecraft:item 1.5 -60 6.5 {PickupDelay:0s,Item:{id:"aether:leather_gloves",count:1}}"#,
        ]);
        step_ticks_at_once(session, 3);
        run(session, &[SEEN_ON, r#"summon minecraft:item 1.5 -60 6.5 {PickupDelay:0s,Item:{id:"aether:iron_gloves",count:1}}"#]);
        step_ticks_at_once(session, 3);
        run(session, &[SEEN_ON, "execute if entity @e[type=item]", "data get entity @e[tag=foe,limit=1] PersistenceRequired", "damage @e[tag=foe,limit=1] 100 minecraft:player_attack by @s"]);
        run(session, &["execute if entity @e[type=item,nbt={Item:{id:\"aether:iron_gloves\"}}]", "execute if entity @e[type=item,nbt={Item:{id:\"aether:leather_gloves\"}}]"]);
        // Which way they fly is luck.
        sweep(session);
        step_ticks_at_once(session, 25);
        sweep(session);
    }
    run(session, &["gamerule mob_drops false"]);
}

/// Accessories and armor at work on whoever isn't a player.
fn at_work(session: &mut Session) {
    // Which ticks of a fall are shown goes by the wall clock.
    session.transcript.hidden_mover_kinds.push(calcite_data::entity_type_id(STAND).expect("there are armor stands") as i32);
    run(session, &["setblock 1 -61 6 minecraft:water", &worn_stand("ice_ring", RING, "2.5 -60 6.5")]);
    step_ticks_at_once(session, 3);
    run(session, &["execute if block 1 -61 6 minecraft:ice", SEEN_ON, "kill @e[tag=foe]", "setblock 1 -61 6 minecraft:stone"]);
    for (item, slot) in [("golden_feather", MISC), ("iron_bubble", MISC)] {
        run(session, &["setblock 2 -59 6 minecraft:powder_snow", "setblock 2 -60 6 minecraft:powder_snow", &worn_stand(item, slot, "2.5 -50 6.5")]);
        for ticks in [10, 20, 30] {
            step_ticks_at_once(session, ticks);
            run(session, &["data get entity @e[tag=foe,limit=1] Pos", "data get entity @e[tag=foe,limit=1] Motion", "data get entity @e[tag=foe,limit=1] fall_distance"]);
        }
        run(session, &["kill @e[tag=foe]", "fill 2 -60 6 2 -59 6 minecraft:air"]);
    }
    run(session, &[&worn_stand("shield_of_repulsion", MISC, "0.5 -60 6.5")]);
    step_ticks_at_once(session, 2);
    run(session, &[r#"summon minecraft:arrow 4.5 -59 6.5 {Tags:["shot"],Motion:[-1.0d,0.0d,0.0d],NoGravity:1b}"#]);
    for ticks in [3, 1, 2] {
        step_ticks_at_once(session, ticks);
        run(session, &["data get entity @e[tag=shot,limit=1] Pos", "data get entity @e[tag=shot,limit=1] Motion"]);
    }
    run(session, &[SEEN_ON, "kill @e[tag=shot]", "kill @e[tag=foe]"]);
    let armor = PIECES.map(|(slot, piece)| format!(r#"{slot}:{{id:"aether:phoenix_{piece}"}}"#)).join(",");
    for gloves in ["phoenix_gloves", "iron_gloves"] {
        run(session, &[&format!(r#"summon minecraft:husk 1.5 -60 2.5 {{NoAI:1b,Silent:1b,OnGround:1b,UUID:[I;1,2,10,5],Tags:["foe"],Fire:100s,equipment:{{{armor}}}}}"#)]);
        dispense(session, &format!(r#"{{Slot:0b,id:"aether:{gloves}"}}"#));
        step_ticks_at_once(session, 3);
        run(session, &["damage @e[tag=foe,limit=1] 3 minecraft:in_fire", "data get entity @e[tag=foe,limit=1] Health", "data get entity @e[tag=foe,limit=1] Fire", "kill @e[tag=foe]"]);
        step_ticks_at_once(session, 25);
    }
    sweep(session);
}

const RING: usize = 3;
const MISC: usize = 6;
const SLOTS: usize = 8;

/// A stand that already wears something.
fn worn_stand(item: &str, worn_in: usize, at: &str) -> String {
    let items = (0..SLOTS).map(|slot| if slot == worn_in { format!(r#"{{id:"aether:{item}",count:1}}"#) } else { "{}".to_owned() }).collect::<Vec<_>>().join(",");
    format!(r#"summon {STAND} {at} {{UUID:[I;1,2,10,4],Tags:["foe"],"fabric:attachments":{{"aether:accessories":{{items:[{items}],hidden:[0b,0b,0b,0b,0b,0b,0b,0b]}}}}}}"#)
}

fn dispensed(session: &mut Session) {
    // Out of reach of what flies out, which way is luck.
    run(session, &["tp @s -5.5 -60 -5.5 0 0"]);
    for (block, item) in [
        ("minecraft:water", "skyroot_bucket"),
        ("minecraft:powder_snow", "skyroot_bucket"),
        ("minecraft:lava", "skyroot_bucket"),
        ("minecraft:stone", "skyroot_bucket"),
        ("minecraft:air", "skyroot_water_bucket"),
        ("minecraft:stone", "skyroot_water_bucket"),
        ("minecraft:air", "skyroot_powder_snow_bucket"),
        ("minecraft:dirt", "swet_ball"),
        ("minecraft:stone", "swet_ball"),
        ("aether:aether_grass_block", "ambrosium_shard"),
        ("minecraft:stone", "ambrosium_shard"),
    ] {
        run(session, &[&format!("setblock 1 -60 2 {block} strict")]);
        dispense(session, &format!(r#"{{Slot:0b,id:"aether:{item}",count:1}}"#));
        run(session, &["execute if block 1 -60 2 minecraft:air", &format!("execute if block 1 -60 2 {block}"), "fill 0 -60 1 2 -60 3 minecraft:air"]);
        sweep(session);
    }
}

/// A piglin that sees the player leaves them be for golden gloves.
fn onlookers(session: &mut Session) {
    let hand = Sequence::default();
    run(session, &["tp @s 0.5 -60 0.5 0 0"]);
    session.transcript.hidden_mover_kinds.push(calcite_data::entity_type_id("minecraft:piglin").expect("there are piglins") as i32);
    for gloves in ["golden_gloves", "iron_gloves"] {
        hold(session, &format!("aether:{gloves}"));
        session.step(&format!("puts on {gloves}"), &[hand.use_item(MAIN_HAND, AHEAD)], MOB_SETTLE);
        run(session, &[
            "fill 5 -60 5 7 -58 7 minecraft:barrier",
            "fill 6 -60 6 6 -58 6 minecraft:air",
            r#"summon minecraft:piglin 6.5 -60 6.5 {Silent:1b,IsImmuneToZombification:1b,CannotHunt:1b,PersistenceRequired:1b,UUID:[I;1,2,10,6],Tags:["foe"]}"#,
        ]);
        step_ticks_at_once(session, 60);
        run(session, &[r#"data get entity @e[tag=foe,limit=1] Brain.memories."minecraft:angry_at".value"#, "tp @e[tag=foe] 0.5 -300 0.5", "kill @e[tag=foe]"]);
        step_ticks_at_once(session, 25);
        run(session, &["fill 5 -60 5 7 -58 7 minecraft:air"]);
        undress(session);
    }
}

const WEARER: &[&str] = &["data get entity @e[tag=foe,limit=1] Pos", "data get entity @e[tag=foe,limit=1] Motion", "data get entity @e[tag=foe,limit=1] Health", "data get entity @e[tag=foe,limit=1] Fire"];
/// Long enough for a mob that stands still to come to rest.
const REST: u64 = 60;
const PENDANT: usize = 0;
const GLOVES: usize = 5;

pub fn compare_wearers(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), WEARERS_GROUP, &[(OPERATOR, wearers)])
}

/// Out of the player's sight, as which tick a tracker sends in depends on when a step lands.
fn wearers(session: &mut Session) {
    run(session, FIELD);
    run(session, &["forceload add 384 -16 431 31", "fill 386 -61 -6 420 -61 6 minecraft:stone"]);
    session.step("lets the far chunks load", &[], MOB_SETTLE);
    froze_beside(session);
    renewed(session);
    bathed(session);
    resized(session);
}

/// A mob that can't walk off, once it has come to rest.
fn resting(session: &mut Session, kind: &str) {
    run(session, &[&format!(
        r#"summon {kind} 400.5 -60 0.5 {{Silent:1b,PersistenceRequired:1b,UUID:[I;1,2,11,1],Tags:["foe"],attributes:[{{id:"minecraft:movement_speed",base:0.0d}}]}}"#
    )]);
    step_ticks_at_once(session, REST);
}

/// Gives it an accessory, which no command of the game's can.
fn decked(session: &mut Session, item: &str, worn_in: usize) {
    let items = (0..SLOTS).map(|slot| if slot == worn_in { format!(r#"{{id:"aether:{item}",count:1}}"#) } else { "{}".to_owned() }).collect::<Vec<_>>().join(",");
    run(session, &[&format!(r#"data merge entity @e[tag=foe,limit=1] {{"fabric:attachments":{{"aether:accessories":{{items:[{items}],hidden:[0b,0b,0b,0b,0b,0b,0b,0b]}}}}}}"#)]);
}

fn gone(session: &mut Session) {
    run(session, &["kill @e[tag=foe]"]);
    step_ticks_at_once(session, 25);
    run(session, &["kill @e[type=minecraft:item]", "kill @e[type=minecraft:experience_orb]"]);
}

/// Water that turns up beside a mob at rest freezes by what it wears.
fn froze_beside(session: &mut Session) {
    for kind in ["minecraft:husk", "minecraft:skeleton"] {
        resting(session, kind);
        decked(session, "ice_pendant", PENDANT);
        step_ticks_at_once(session, REST);
        run(session, &["setblock 399 -61 0 minecraft:water"]);
        step_ticks_at_once(session, 3);
        run(session, &["execute if block 399 -61 0 minecraft:ice", "setblock 399 -61 0 minecraft:stone"]);
        gone(session);
    }
}

/// Crystalite armor gives its effects anew every so often.
fn renewed(session: &mut Session) {
    resting(session, "minecraft:husk");
    for (slot, piece) in [("feet", "boots"), ("legs", "leggings"), ("head", "helmet"), ("chest", "chestplate")] {
        run(session, &[&format!("item replace entity @e[tag=foe] armor.{slot} with betterend:crystalite_{piece}")]);
        for ticks in [1, 40] {
            step_ticks_at_once(session, ticks);
            for effect in ["speed", "haste", "regeneration"] {
                run(session, &[&format!(r#"data get entity @e[tag=foe,limit=1] active_effects[{{id:"minecraft:{effect}"}}].duration"#)]);
            }
        }
    }
    gone(session);
}

/// Whole sets of armor, in what they are made for.
fn bathed(session: &mut Session) {
    for (set, fluid) in [("phoenix", "lava"), ("neptune", "water"), ("phoenix", "water"), ("neptune", "lava")] {
        resting(session, "minecraft:husk");
        decked(session, &format!("{set}_gloves"), GLOVES);
        for (slot, piece) in PIECES {
            run(session, &[&format!("item replace entity @e[tag=foe] armor.{slot} with aether:{set}_{piece}")]);
        }
        step_ticks_at_once(session, REST);
        run(session, &["fill 399 -60 -1 401 -59 1 minecraft:barrier", &format!("fill 400 -60 0 400 -59 0 minecraft:{fluid}")]);
        for ticks in [1, 5, 20] {
            step_ticks_at_once(session, ticks);
            run(session, WEARER);
        }
        run(session, &["fill 399 -60 -1 401 -59 1 minecraft:air"]);
        gone(session);
    }
}

/// A mob's new size counts from the end of its tick, and moves it out of the walls it grew into.
fn resized(session: &mut Session) {
    run(session, &["fill 399 -60 -1 399 -57 1 minecraft:stone", "fill 400 -60 -1 402 -57 -1 minecraft:stone"]);
    for kind in ["minecraft:pig", "minecraft:husk", "minecraft:chicken"] {
        resting(session, kind);
        for scale in ["1.5", "3.0", "0.5", "2.0"] {
            run(session, &[&format!("attribute @e[tag=foe,limit=1] minecraft:scale base set {scale}")]);
            for _ in 0..3 {
                step_ticks_at_once(session, 1);
                run(session, &WEARER[..2]);
            }
            step_ticks_at_once(session, REST);
        }
        gone(session);
    }
    run(session, &["fill 399 -60 -1 402 -57 1 minecraft:air"]);
}
