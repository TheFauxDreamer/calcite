//! The Aether's bosses against the modpack's Fabric server (see `fabric.rs`).
//!
//! `aether-slider`: a slider asleep in its room, struck in vain, woken, running into a player, left alone, woken again
//! and killed; and one that breaks out of glass.
//!
//! `aether-queen`: the Valkyrie Queen talked to, paid, struck from her room and from outside it, and killed; and one
//! with a pig that keeps hurting her.
//!
//! `aether-sun-spirit`: the Sun Spirit heard out, struck with his own ice and killed; one flying about; and one that
//! dies in the Aether, whose day ends.
//!
//! What a boss does with its wits hangs on luck, so a fight in the player's sight lasts only a tick or two.

use std::net::SocketAddr;

use calcite_protocol::play;

use super::aether::{EMPTY_SLOT, MOB_SETTLE, hex_of, leave_nothing, payload, summon, sweep, use_on};
use super::commands::{run, step_ticks_at_once};
use super::{fabric, passive_shield};
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const SLIDER_GROUP: &str = "aether-slider";
pub const QUEEN_GROUP: &str = "aether-queen";
/// Saved as [`thanked`] says.
pub const BACKER: &str = "Backer";
pub const SUN_SPIRIT_GROUP: &str = "aether-sun-spirit";
const FIELD: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule natural_health_regeneration false",
    "gamerule mob_drops false",
    "tp @s 0.5 -60 0.5 0 0",
    "gamemode survival",
    "clear @s",
    "tick freeze",
    "forceload add 384 -16 431 31",
];
/// The room about the player, as a boss knows it.
const ROOM: &str = "Dungeon:{origin_coordinates:[4.0d,-60.0d,4.0d],min_bounds:[-6.0d,-62.0d,-6.0d],max_bounds:[10.0d,-50.0d,10.0d],dungeon_players:[]}";
const SHOW: &str = "aether:add_custom_bossbar";
const UUID_DIGITS: usize = 32;

/// A boss's bar goes by an id that is its luck.
pub(super) fn forget_bars(session: &mut Session) {
    let show = hex_of(SHOW);
    let packets = &mut session.transcript.packets;
    let mut bars: Vec<String> = Vec::new();
    for entry in packets.iter() {
        if let Some(at) = entry.find(&show).map(|at| at + show.len())
            && let Some(id) = entry.get(at..at + UUID_DIGITS)
            && !bars.iter().any(|bar| bar == id)
        {
            bars.push(id.to_owned());
        }
    }
    for entry in packets.iter_mut() {
        for (index, bar) in bars.iter().enumerate() {
            *entry = entry.replace(bar.as_str(), &format!("bar {index} "));
        }
    }
}

fn strike(session: &mut Session, label: &str, slot: i16, target: i32) {
    session.step(label, &[super::interaction::select(slot), play::attack(target), super::sight::punch()], MOB_SETTLE);
}

/// Walls it takes with it when it falls, by the rock of its dungeon.
fn walls(session: &mut Session, stone: &str, trapped: bool) {
    let mut built = vec![
        format!("setblock 8 -60 8 aether:locked_{stone}"),
        format!("setblock 8 -59 8 aether:boss_doorway_{stone}[invisible=true]"),
        format!("setblock 8 -58 8 aether:treasure_doorway_{stone}[facing=east]"),
    ];
    if trapped {
        built.push(format!("setblock 8 -57 8 aether:trapped_{stone}"));
    }
    let built: Vec<&str> = built.iter().map(String::as_str).collect();
    run(session, &built);
}

fn walls_gone(session: &mut Session) {
    run(session, &["fill 8 -60 8 8 -56 8 minecraft:air"]);
}

const SLIDER: &str = "aether:slider";

pub fn compare_slider(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), SLIDER_GROUP, &[(OPERATOR, slider)])
}

fn slider(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    // The water it evaporates goes up in smoke anywhere about it.
    session.transcript.scattered_particles = true;
    session.transcript.attributes_last = true;
    run(session, FIELD);
    walls(session, "carved_stone", false);
    run(session, &["setblock 8 -56 8 aether:locked_sentry_stone", "setblock 6 -60 4 minecraft:water", "give @s minecraft:stick", "give @s aether:skyroot_pickaxe"]);
    let slider = summon(session, SLIDER, &[&format!(r#"summon aether:slider 4 -60 4 {{Silent:0b,UUID:[I;1,2,8,1],Tags:["foe"],{ROOM}}}"#)]);
    let [slider] = slider[..] else {
        return session.transcript.note(format!("one slider was to be summoned, not {slider:?}"));
    };
    run(session, &["data get entity @e[tag=foe,limit=1]", "data get entity @e[tag=foe,limit=1] attributes"]);
    step_ticks_at_once(session, 3);
    run(session, &["execute if block 6 -60 4 minecraft:air", r#"data modify entity @e[tag=foe,limit=1] CustomName set value "Rock""#]);
    step_ticks_at_once(session, 1);
    use_on(session, "strokes the slider", EMPTY_SLOT, slider);
    run(session, &["tp @s 2.5 -60 1.5 0 0"]);
    strike(session, "strikes it with a stick", 0, slider);
    strike(session, "strikes it again at once", 0, slider);
    step_ticks_at_once(session, 16);
    run(session, &["damage @e[tag=foe,limit=1] 5 minecraft:arrow by @s", "damage @e[tag=foe,limit=1] 5 minecraft:lava", "damage @e[tag=foe,limit=1] 5 minecraft:generic"]);
    run(session, &["tp @s 20.5 -60 0.5 0 0"]);
    step_ticks_at_once(session, 16);
    run(session, &["item replace entity @s weapon.mainhand with aether:skyroot_pickaxe", "damage @e[tag=foe,limit=1] 5 minecraft:player_attack by @s", "tp @s 0.5 -60 0.5 0 0", "clear @s", "give @s minecraft:stick", "give @s aether:skyroot_pickaxe"]);
    step_ticks_at_once(session, 2);
    run(session, &["tp @s 2.5 -60 1.5 0 0"]);
    // In the tick after it wakes it runs into whoever is beside it.
    strike(session, "wakes it", 1, slider);
    // Which tick of its way is shown goes by the wall clock.
    session.transcript.hidden_movers.push(slider);
    run(session, &["data get entity @e[tag=foe,limit=1] Health", "data get entity @e[tag=foe,limit=1] BossFight", "data get entity @e[tag=foe,limit=1] Awake", "execute if block 8 -59 8 aether:boss_doorway_carved_stone[invisible=false]"]);
    step_ticks_at_once(session, 1);
    run(session, &["tp @s 20.5 -60 0.5 0 0"]);
    step_ticks_at_once(session, 1);
    run(session, &["execute if block 8 -59 8 aether:boss_doorway_carved_stone[invisible=true]", "data get entity @e[tag=foe,limit=1] Awake", "data get entity @e[tag=foe,limit=1] Pos", "tp @s 0.5 -60 0.5 0 0"]);
    step_ticks_at_once(session, 2);
    // What it was about to do as it fell asleep is luck, and has it slide a little.
    run(session, &["tp @e[tag=foe] 4 -60 4", "damage @e[tag=foe,limit=1] 5 minecraft:player_attack by @s", "data get entity @e[tag=foe,limit=1] Dungeon.dungeon_players", "damage @e[tag=foe,limit=1] 1000 minecraft:player_attack by @s"]);
    step_ticks_at_once(session, 25);
    run(session, &["execute if entity @e[tag=foe]", "execute if block 8 -58 8 aether:skyroot_trapdoor[facing=east]", "execute if block 8 -56 8 aether:sentry_stone", "advancement revoke @s everything", "gamerule mob_drops true", "clear @s"]);
    walls_gone(session);
    leave_nothing(session, &["kill @e[tag=foe]"]);
    forget_bars(session);
    in_glass(session);
    leave_nothing(session, &["kill @e[tag=foe]"]);
    sweep(session);
    run(session, &["forceload remove 384 -16 431 31"]);
}

/// Which way it goes first is luck, but it leaves nothing whole about it.
fn in_glass(session: &mut Session) {
    // Seeing so far, it looks through the chunks in between, which only Fabric makes for that.
    run(session, &[
        "forceload add 160 -16 383 15",
        "fill 396 -61 -4 404 -53 4 minecraft:barrier outline",
        "fill 398 -60 -2 401 -57 1 minecraft:glass",
        "fill 399 -60 -1 400 -59 0 minecraft:air",
        r#"summon aether:slider 400 -60 0 {Silent:1b,UUID:[I;1,2,8,2],Tags:["foe","caged"]}"#,
        "item replace entity @s weapon.mainhand with aether:skyroot_pickaxe",
        "damage @e[tag=caged,limit=1] 5 minecraft:player_attack by @s",
        "attribute @e[tag=caged,limit=1] minecraft:follow_range base set 1000",
        "data get entity @e[tag=caged,limit=1] Awake",
    ]);
    step_ticks_at_once(session, 200);
    run(session, &["execute if block 398 -60 0 minecraft:air", "execute if entity @e[tag=caged,x=396,dx=8,y=-61,dy=8,z=-4,dz=8]", "clear @s", "fill 396 -61 -4 404 -53 4 minecraft:air", "forceload remove 160 -16 383 15"]);
}

const QUEEN: &str = "aether:valkyrie_queen";
const ANSWER: &str = "aether:set_npc_interaction_action";

pub fn compare_queen(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), QUEEN_GROUP, &[(OPERATOR, queen), (BACKER, thanked), (BACKER, not_again), (OPERATOR, provoked)])
}

/// Beat a boss a login ago, so the mod's one message about its supporters comes now.
fn thanked(session: &mut Session) {
    asks_for_help(session);
}

/// `/help`, without the command of Passive Shield's library, which isn't ported.
fn asks_for_help(session: &mut Session) {
    run(session, &["help"]);
    if fabric::runnable(passive_shield::GROUP) {
        let line: String = format!("/{} ", passive_shield::LIBRARY_COMMAND).bytes().map(|byte| format!("{byte:02x}")).collect();
        session.transcript.packets.retain(|packet| !packet.contains(&line));
    }
}

fn not_again(session: &mut Session) {
    asks_for_help(session);
}

fn answer(session: &mut Session, label: &str, queen: i32, choice: u8) {
    let mut data = queen.to_be_bytes().to_vec();
    data.push(choice);
    session.step(label, &[payload(ANSWER, &data)], MOB_SETTLE);
}

fn queen(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.attributes_last = true;
    run(session, FIELD);
    // Kept loaded between the sessions, or its palettes shrink.
    run(session, &["forceload add -16 -16 15 15"]);
    walls(session, "angelic_stone", true);
    run(session, &["setblock 12 -60 12 aether:locked_light_angelic_stone", "setblock 11 -60 12 aether:trapped_light_angelic_stone", "fill 1 -61 2 3 -57 4 minecraft:barrier outline", "fill 2 -60 3 2 -58 3 minecraft:air"]);
    let queen = summon(session, QUEEN, &[&format!(
        r#"summon aether:valkyrie_queen 2.5 -60 3.5 {{UUID:[I;1,2,8,3],Tags:["foe"],{ROOM},DungeonBoundsMinX:-10d,DungeonBoundsMinY:-61d,DungeonBoundsMinZ:-10d,DungeonBoundsMaxX:14d,DungeonBoundsMaxY:-50d,DungeonBoundsMaxZ:14d}}"#
    )]);
    let [queen] = queen[..] else {
        return session.transcript.note(format!("one queen was to be summoned, not {queen:?}"));
    };
    run(session, &["data get entity @e[tag=foe,limit=1] attributes", "data get entity @e[tag=foe,limit=1] BossName"]);
    step_ticks_at_once(session, 2);
    strike(session, "strikes her in vain", EMPTY_SLOT, queen);
    use_on(session, "greets her", EMPTY_SLOT, queen);
    use_on(session, "greets her again", EMPTY_SLOT, queen);
    answer(session, "asks where this is", queen, 0);
    use_on(session, "greets her once more", EMPTY_SLOT, queen);
    answer(session, "asks for a fight with no medals", queen, 1);
    answer(session, "thinks better of it", queen, 2);
    answer(session, "takes leave", queen, 3);
    run(session, &["give @s aether:victory_medal 7", "item replace entity @s weapon.offhand with aether:victory_medal 2", "item replace entity @s inventory.3 with aether:victory_medal 4", "difficulty peaceful"]);
    answer(session, "asks for a fight in peace", queen, 1);
    run(session, &["difficulty normal"]);
    answer(session, "pays for a fight", queen, 1);
    run(session, &["data get entity @s Inventory", "data get entity @s equipment", "data get entity @e[tag=foe,limit=1] Ready"]);
    use_on(session, "greets her when she is ready", EMPTY_SLOT, queen);
    run(session, &["tp @s 20.5 -60 0.5 0 0", "damage @e[tag=foe,limit=1] 5 minecraft:player_attack by @s", "tp @s 0.5 -60 0.5 0 0", "damage @e[tag=foe,limit=1] 5 minecraft:lava", "clear @s"]);
    step_ticks_at_once(session, 2);
    run(session, &["damage @e[tag=foe,limit=1] 5 minecraft:player_attack by @s", "data get entity @e[tag=foe,limit=1] Health", "data get entity @e[tag=foe,limit=1] BossFight"]);
    use_on(session, "greets her as she fights", EMPTY_SLOT, queen);
    // Which ticks of her last leap are shown goes by the wall clock.
    session.transcript.hidden_movers.push(queen);
    run(session, &["damage @e[tag=foe,limit=1] 1000 minecraft:player_attack by @s"]);
    step_ticks_at_once(session, 25);
    run(session, &["execute if entity @e[tag=foe]", "execute if block 12 -60 12 aether:light_angelic_stone", "execute if block 11 -60 12 aether:light_angelic_stone", "execute if block 8 -58 8 aether:skyroot_trapdoor[facing=east]", "execute if block 8 -57 8 aether:angelic_stone", "advancement revoke @s everything", "fill 11 -60 12 12 -60 12 minecraft:air", "fill 1 -61 2 3 -57 4 minecraft:air", "fill 1 -61 2 3 -61 4 minecraft:grass_block"]);
    walls_gone(session);
    leave_nothing(session, &["kill @e[tag=foe]"]);
    forget_bars(session);
    sweep(session);
    run(session, &["forceload remove 384 -16 431 31"]);
}

/// She breaks through glass to a pig, and calls thunder on it.
fn provoked(session: &mut Session) {
    run(session, FIELD);
    run(session, &[
        "fill 398 -61 -2 410 -51 10 minecraft:barrier outline",
        "fill 404 -60 -1 404 -57 9 minecraft:glass",
        r#"summon aether:valkyrie_queen 401.5 -60 4.5 {Ready:1b,Silent:1b,Tags:["foe","mistress"]}"#,
        r#"summon minecraft:pig 407.5 -60 4.5 {NoAI:1b,Silent:1b,Health:1000f,attributes:[{id:"minecraft:max_health",base:1000.0d}],Tags:["bait","mark"]}"#,
    ]);
    for _ in 0..4 {
        run(session, &["damage @e[tag=mistress,limit=1] 1 minecraft:mob_attack by @e[tag=mark,limit=1]"]);
        step_ticks_at_once(session, 50);
    }
    run(session, &["execute if entity @e[tag=mark,nbt={Health:1000f}]", "data get entity @e[tag=mistress,limit=1] BossFight", "execute if entity @e[tag=mistress,x=398,dx=12,y=-61,dy=11,z=-2,dz=12]"]);
    for _ in 0..6 {
        run(session, &["damage @e[tag=mistress,limit=1] 1 minecraft:mob_attack by @e[tag=mark,limit=1]"]);
        step_ticks_at_once(session, 50);
    }
    // How much of the glass is left and whether a crystal is about are luck.
    let start = session.transcript.packets.len();
    run(session, &["gamerule log_admin_commands false"]);
    leave_nothing(session, &["kill @e[tag=foe]", "kill @e[tag=bait]", "kill @e[type=aether:thunder_crystal]", "fill 398 -61 -2 410 -51 10 minecraft:air"]);
    session.transcript.packets.truncate(start);
    run(session, &["gamerule log_admin_commands true", "forceload remove 384 -16 431 31"]);
}

const SUN_SPIRIT: &str = "aether:sun_spirit";

pub fn compare_sun_spirit(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), SUN_SPIRIT_GROUP, &[(OPERATOR, sun_spirit)])
}

fn sun_spirit(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_particles = true;
    session.transcript.attributes_last = true;
    session.transcript.mask_mob_heads = true;
    run(session, FIELD);
    walls(session, "hellfire_stone", false);
    run(session, &["setblock 8 -56 8 aether:locked_light_hellfire_stone", "setblock 6 -57 4 minecraft:water", "setblock 5 -60 4 minecraft:glass"]);
    let spirit = summon(session, SUN_SPIRIT, &[&format!(
        r#"summon aether:sun_spirit 2.5 -59 3.5 {{UUID:[I;1,2,8,4],OffsetX:2.5d,OffsetY:-59d,OffsetZ:3.5d,Tags:["foe"],{ROOM}}}"#
    )]);
    // Which way the minion looks that his ice calls is luck.
    session.transcript.scattered_kinds.push(calcite_data::entity_type_id("aether:fire_minion").expect("there are fire minions") as i32);
    let [spirit] = spirit[..] else {
        return session.transcript.note(format!("one sun spirit was to be summoned, not {spirit:?}"));
    };
    run(session, &["data get entity @e[tag=foe,limit=1]", "data get entity @e[tag=foe,limit=1] attributes"]);
    step_ticks_at_once(session, 3);
    run(session, &["execute if block 6 -57 4 minecraft:air"]);
    strike(session, "strikes him in vain", EMPTY_SLOT, spirit);
    run(session, &["difficulty peaceful"]);
    use_on(session, "greets him in peace", EMPTY_SLOT, spirit);
    run(session, &["difficulty normal"]);
    use_on(session, "greets him again at once", EMPTY_SLOT, spirit);
    // Where he looks between two words is luck.
    session.transcript.hidden_movers.push(spirit);
    for line in 0..10 {
        step_ticks_at_once(session, 15);
        use_on(session, &format!("hears him, {line}"), EMPTY_SLOT, spirit);
    }
    run(session, &["data get entity @e[tag=foe,limit=1] BossFight", "data get entity @e[tag=foe,limit=1] ChatLine", "execute if block 8 -59 8 aether:boss_doorway_hellfire_stone[invisible=false]"]);
    // His own ice, thrown by the player: a minion comes, and he can be struck.
    run(session, &[
        r#"summon aether:ice_crystal 400.5 -50 0.5 {Tags:["ice"]}"#,
        "damage @e[tag=foe,limit=1] 7 aether:ice_crystal by @e[tag=ice,limit=1] from @s",
        "kill @e[tag=ice]",
        "execute if entity @e[type=aether:fire_minion]",
        "tp @e[type=aether:fire_minion] 400.5 -60 20.5",
        "damage @e[tag=foe,limit=1] 7 minecraft:generic",
    ]);
    strike(session, "strikes him while he is frozen", EMPTY_SLOT, spirit);
    run(session, &["data get entity @e[tag=foe,limit=1] Health", "damage @e[tag=foe,limit=1] 1000 minecraft:player_attack by @s"]);
    step_ticks_at_once(session, 25);
    run(session, &["execute if entity @e[tag=foe]", "execute if block 8 -56 8 aether:light_hellfire_stone", "execute if block 8 -58 8 minecraft:air", "advancement revoke @s everything", "kill @e[type=aether:fire_minion]"]);
    // One who has heard it all before.
    let again = summon(session, SUN_SPIRIT, &[r#"summon aether:sun_spirit 2.5 -59 3.5 {NoAI:1b,UUID:[I;1,2,8,5],Tags:["foe"]}"#]);
    if let [again] = again[..] {
        use_on(session, "greets another", EMPTY_SLOT, again);
    }
    run(session, &["data get entity @e[tag=foe,limit=1] ChatLine"]);
    walls_gone(session);
    leave_nothing(session, &["kill @e[tag=foe]"]);
    forget_bars(session);
    flying_about(session);
    day_ending(session);
    sweep(session);
    run(session, &["forceload remove 384 -16 431 31"]);
}

/// Where he goes is luck, though not how far, nor how often he throws something.
fn flying_about(session: &mut Session) {
    run(session, &[
        "fill 388 -61 -12 412 -49 12 minecraft:barrier outline",
        // Bright, or where he set fires would show in the saved light.
        "fill 389 -61 -11 411 -61 11 minecraft:glowstone",
        r#"summon aether:sun_spirit 400.5 -57 0.5 {Silent:1b,BossFight:1b,OffsetX:400.5d,OffsetY:-57d,OffsetZ:0.5d,Tags:["foe","aloft"]}"#,
    ]);
    for _ in 0..3 {
        step_ticks_at_once(session, 110);
        run(session, &[
            "execute if entity @e[tag=aloft,x=389.5,dx=22,y=-58,dy=2,z=-10.5,dz=22]",
            "execute if entity @e[type=aether:fire_crystal]",
            "execute if entity @e[type=aether:ice_crystal]",
        ]);
    }
    run(session, &["kill @e[tag=foe]"]);
    step_ticks_at_once(session, 25);
    // One may have slipped out by a corner to where time stands still.
    run(session, &["execute if entity @e[tag=foe]", "execute if entity @e[type=aether:fire_crystal,x=388,dx=23,y=-61,dy=11,z=-12,dz=23]"]);
    // So whether there is one left is luck too, and nobody is told.
    run(session, &["gamerule log_admin_commands false", "gamerule send_command_feedback false"]);
    for crystal in ["fire_crystal", "ice_crystal"] {
        session.step("clears away what slipped out", &[play::chat_command(&format!("execute as @e[type=aether:{crystal}] run kill @s"))], MOB_SETTLE);
    }
    run(session, &["gamerule send_command_feedback true", "gamerule log_admin_commands true", "fill 388 -61 -12 412 -49 12 minecraft:air"]);
    // The fires' own ticks run out.
    step_ticks_at_once(session, 45);
    // That alone doesn't have a chunk saved again, so one saved before would keep them.
    run(session, &["fill 388 -61 -12 412 -61 12 minecraft:grass_block"]);
}

fn day_ending(session: &mut Session) {
    run(session, &[
        "execute in aether:the_aether run forceload add 640 640",
        "execute in aether:the_aether run aether eternal_day query",
        r#"execute in aether:the_aether run summon aether:sun_spirit 644.5 250 644.5 {NoAI:1b,Tags:["foe","setting"]}"#,
        "execute in aether:the_aether run kill @e[tag=setting]",
        "execute in aether:the_aether run aether eternal_day query",
        "execute in aether:the_aether run aether eternal_day set true",
        "execute in aether:the_aether run forceload remove 640 640",
    ]);
}
