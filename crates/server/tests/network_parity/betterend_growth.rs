//! Better End's features one by one, against the modpack's Fabric server (see `fabric.rs`).
//!
//! `betterend-placed`: each feature of the mod placed by command on dry ground, in a cave and in a lake, all of them on a
//! patchwork of the End's grounds. Nothing else is decorated here, so unlike in `betterend-features` no block may differ.
//!
//! `betterend-growing`: every sapling, seed, crop and small mushroom that bone meal makes something of, fed by dispensers.

use std::collections::BTreeSet;
use std::fs;
use std::net::SocketAddr;
use std::time::Duration;

use serde_json::Value;

use calcite_protocol::play;

use super::commands::run;
use super::join::Session;
use super::players::OPERATOR;
use super::scenario::compare_scenarios;

pub const PLACED_GROUP: &str = "betterend-placed";
pub const GROWING_GROUP: &str = "betterend-growing";

/// The top of the ground of two sites; sulphur hills go no higher, and few features go below 57.
const GROUND: i32 = 66;
/// The cave's floor, low enough for the coat of moss that caves get.
const CAVE_FLOOR: i32 = 42;
const BOTTOM: i32 = 26;
const HALF: i32 = 28;
const TOP: i32 = GROUND + 110;
const CEILING: i32 = CAVE_FLOOR + 18;
const LAKE_BED: i32 = GROUND - 12;
const CAVE_HALF: i32 = 20;
const LAKE_HALF: i32 = 24;

const GROUNDS: [&str; 19] = [
    "betterend:end_moss",
    "end_stone",
    "betterend:chorus_nylium",
    "betterend:amber_moss",
    "betterend:cave_moss",
    "betterend:crystal_moss",
    "betterend:jungle_moss",
    "betterend:pink_moss",
    "betterend:rutiscus",
    "betterend:sangnum",
    "betterend:shadow_grass",
    "betterend:end_mycelium",
    "betterend:mossy_dragon_bone",
    "betterend:mossy_obsidian",
    "betterend:pallidium_full",
    "betterend:brimstone",
    "betterend:sulphuric_rock",
    "betterend:umbralith",
    "betterend:endstone_dust",
];
const LOGS: [&str; 4] = ["betterend:umbrella_tree_log", "betterend:mossy_glowshroom_log", "betterend:lucernia_log", "betterend:dragon_tree_bark"];

#[derive(Clone, Copy)]
struct Site {
    x: i32,
    biome: &'static str,
    /// The height at which features go on every kind of ground.
    levels: &'static [i32],
    /// Other places for them, counted from the middle.
    spots: &'static [[i32; 3]],
}

const DRY: Site = Site { x: 0, biome: "betterend:foggy_mushroomland", levels: &[GROUND + 1], spots: &[[-5, GROUND + 4, -7], [6, GROUND + 4, -7], [-5, GROUND + 4, 7], [6, GROUND + 4, 7], [16, GROUND + 1, -15]] };
const CAVE: Site = Site { x: -64, biome: "betterend:lush_aurora_cave", levels: &[CAVE_FLOOR + 1, CEILING - 1], spots: &[[-CAVE_HALF, CAVE_FLOOR + 6, 0], [CAVE_HALF, CAVE_FLOOR + 6, 5]] };
const LAKE: Site = Site { x: 64, biome: "betterend:megalake", levels: &[LAKE_BED + 1], spots: &[[0, GROUND + 1, 0], [0, GROUND, 1]] };
const SITES: [Site; 3] = [DRY, CAVE, LAKE];

impl Site {
    fn spots(&self) -> impl Iterator<Item = [i32; 3]> {
        let grounds = self.levels.iter().flat_map(|&y| (0..GROUNDS.len() as i32).map(move |z| [0, y, z]));
        let x = self.x;
        grounds.chain(self.spots.iter().copied()).map(move |[dx, y, z]| [x + dx, y, z])
    }
}

pub fn compare_placed(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), PLACED_GROUP, &[(OPERATOR, placed)])
}

pub fn compare_growing(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), GROWING_GROUP, &[(OPERATOR, growing)])
}

/// The mod's features by name, and those that only a placed feature has, as they are written there.
fn features() -> Vec<String> {
    let folder = calcite_vanilla::modpack_dir().expect("a Fabric group runs on a modpack build").join("packs/betterend/data/betterend/worldgen");
    let files = |kind: &str| {
        let listed = fs::read_dir(folder.join(kind)).expect("the modpack has Better End's features").flatten();
        listed.map(|entry| entry.path()).collect::<BTreeSet<_>>()
    };
    let named = files("feature").into_iter().map(|path| format!("betterend:{}", path.file_stem().expect("a feature has a name").to_string_lossy()));
    let inline = files("placed_feature").into_iter().filter_map(|path| {
        let text = fs::read_to_string(&path).expect("a feature is readable");
        let mut placed: Value = serde_json::from_str(&text).expect("a feature is JSON");
        let feature = placed["feature"].take();
        feature.is_object().then(|| feature.to_string())
    });
    named.chain(inline).collect()
}

fn fill([x1, y1, z1]: [i32; 3], [x2, y2, z2]: [i32; 3], block: &str) -> String {
    format!("fill {x1} {y1} {z1} {x2} {y2} {z2} {block}")
}

/// The patchwork, in rows a block wide, with the first ground through the middle.
fn rows(x: i32, y: i32, half: i32) -> impl Iterator<Item = String> {
    let ground = |z: i32| GROUNDS[(z + HALF * GROUNDS.len() as i32) as usize % GROUNDS.len()];
    (-half..=half).map(move |z| fill([x - half, y, z], [x + half, y, z], ground(z)))
}

/// The site around a hole of this size, between two heights.
fn walls(x: i32, hole: i32, [bottom, top]: [i32; 2]) -> [String; 4] {
    let wall = |[west, north]: [i32; 2], [east, south]: [i32; 2]| fill([x + west, bottom, north], [x + east, top, south], "end_stone");
    [wall([-HALF, -HALF], [-hole - 1, HALF]), wall([hole + 1, -HALF], [HALF, HALF]), wall([-hole, -HALF], [hole, -hole - 1]), wall([-hole, hole + 1], [hole, HALF])]
}

/// Builds a site, or puts back what a feature changed of it: a block that is right already is left alone.
fn build(site: Site) -> Vec<String> {
    let Site { x, .. } = site;
    let layer = |hole: i32, [bottom, top]: [i32; 2], block: &str| fill([x - hole, bottom, -hole], [x + hole, top, hole], block);
    let mut commands = Vec::new();
    if x == CAVE.x {
        commands.push(layer(HALF, [BOTTOM, CAVE_FLOOR - 1], "end_stone"));
        commands.extend(walls(x, CAVE_HALF, [CAVE_FLOOR, CEILING]));
        commands.push(layer(CAVE_HALF, [CAVE_FLOOR + 1, CEILING - 1], "air"));
        commands.extend(rows(x, CAVE_FLOOR, CAVE_HALF));
        commands.extend(rows(x, CEILING, CAVE_HALF));
        commands.push(layer(HALF, [CEILING + 1, CEILING + 6], "end_stone"));
        commands.push(layer(HALF, [CEILING + 7, TOP], "air"));
    } else if x == LAKE.x {
        commands.push(layer(HALF, [BOTTOM, LAKE_BED - 1], "end_stone"));
        commands.extend(walls(x, LAKE_HALF, [LAKE_BED, GROUND]));
        commands.extend(rows(x, LAKE_BED, LAKE_HALF));
        commands.push(layer(LAKE_HALF, [LAKE_BED + 1, GROUND], "water"));
        commands.push(layer(HALF, [GROUND + 1, TOP], "air"));
    } else {
        commands.push(layer(HALF, [BOTTOM, GROUND - 1], "end_stone"));
        commands.extend(rows(x, GROUND, HALF));
        commands.push(layer(HALF, [GROUND + 1, TOP], "air"));
        for ([dx, dz], log) in [[-7, -7], [7, -7], [-7, 7], [7, 7]].into_iter().zip(LOGS) {
            commands.push(fill([x + dx, GROUND + 1, dz], [x + dx + 1, GROUND + 9, dz + 1], log));
        }
        // Something for a silk moth nest to hang from.
        commands.push(fill([x + 15, GROUND + 12, -16], [x + 17, GROUND + 12, -14], LOGS[0]));
    }
    commands
}

/// Runs the commands one after the other and compares what blocks and light they leave.
fn burst(session: &mut Session, label: &str, commands: &[String]) {
    session.burst(label, &packets(commands));
}

fn packets(commands: &[String]) -> Vec<Vec<u8>> {
    commands.iter().map(|command| play::chat_command(command)).collect()
}

/// How far apart the changes can be when every block of a site is new.
const BUILDING: Duration = Duration::from_secs(4);
const PLACED_SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule max_block_modifications 2000000",
    "gamerule block_drops false",
    "gamerule spawn_mobs false",
    "gamemode spectator",
    "tick freeze",
    "tp @s 0.5 160 40.5 180 40",
];

fn placed(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.burst_outcomes = true;
    session.transcript.hide_light = true;
    run(session, PLACED_SETUP);
    let sites: Vec<String> = SITES.into_iter().flat_map(build).collect();
    session.transcript.hide_system_chat = true;
    session.long_burst("builds the sites", &packets(&sites), BUILDING);
    session.transcript.hide_system_chat = false;
    let biomes = SITES.map(|Site { x, biome, .. }| format!("fillbiome {} {BOTTOM} {} {} {TOP} {HALF} {biome}", x - HALF, -HALF, x + HALF));
    burst(session, "gives the sites their biomes", &biomes);
    let placed: String = b"commands.place.feature.success".iter().map(|byte| format!("{byte:02x}")).collect();
    let mut never = Vec::new();
    for feature in features() {
        let told = session.transcript.packets.len();
        let spots = SITES.iter().flat_map(|site| site.spots().map(|[x, y, z]| format!("place feature {feature} {x} {y} {z}")));
        burst(session, &feature, &spots.collect::<Vec<_>>());
        if !session.transcript.packets[told..].iter().any(|packet| packet.contains(&placed)) {
            never.push(feature);
        }
        session.transcript.hide_system_chat = true;
        burst(session, "puts the sites in order", &sites);
        session.transcript.hide_system_chat = false;
    }
    if !never.is_empty() {
        println!("{PLACED_GROUP}: {} features found no place: {never:?}", never.len());
    }
}

enum Soil {
    On(&'static str),
    /// Hanging from a block high up.
    Under,
    Drowned,
    /// Four of them in a square.
    Square(&'static str),
}

const PLANTS: [([i32; 2], &str, Soil); 25] = [
    ([-84, -70], "dragon_tree_sapling", Soil::On("shadow_grass")),
    ([-42, -70], "helix_tree_sapling", Soil::On("amber_moss")),
    ([0, -70], "lacugrove_sapling", Soil::On("end_moss")),
    ([42, -70], "lucernia_sapling", Soil::On("rutiscus")),
    ([84, -70], "mossy_glowshroom_sapling", Soil::On("end_moss")),
    ([-84, -28], "pythadendron_sapling", Soil::On("chorus_nylium")),
    ([-42, -28], "tenanea_sapling", Soil::On("pink_moss")),
    ([0, -28], "umbrella_tree_sapling", Soil::On("jungle_moss")),
    ([42, -28], "small_jellyshroom[facing=up]", Soil::On("jungle_moss")),
    ([84, -28], "small_amaranita_mushroom", Soil::Square("sangnum")),
    ([-90, 20], "small_amaranita_mushroom", Soil::On("sangnum")),
    ([-70, 20], "blue_vine_seed", Soil::On("end_moss")),
    ([-50, 20], "lanceleaf_seed", Soil::On("amber_moss")),
    ([-30, 20], "glowing_pillar_seed", Soil::On("amber_moss")),
    ([-10, 20], "lumecorn_seed", Soil::On("end_moss")),
    ([10, 20], "blossom_berry_seed", Soil::On("pink_moss")),
    ([30, 20], "amber_root_seed", Soil::On("amber_moss")),
    ([50, 20], "chorus_mushroom_seed", Soil::On("chorus_nylium")),
    ([70, 20], "umbrella_moss", Soil::On("jungle_moss")),
    ([90, 20], "twisted_umbrella_moss", Soil::On("jungle_moss")),
    ([-60, 50], "bulb_vine_seed", Soil::Under),
    ([-30, 50], "cave_pumpkin_seed", Soil::Under),
    ([0, 50], "end_lily_seed", Soil::Drowned),
    ([30, 50], "end_lotus_seed", Soil::Drowned),
    ([60, 50], "hydralux_sapling", Soil::Drowned),
];
const FIELD: i32 = -61;
const HIGH: i32 = -40;
const PULSES: usize = 60;
const GROWING_SETUP: &[&str] = &[
    "gamerule random_tick_speed 0",
    "gamerule max_block_modifications 2000000",
    "gamerule spawn_mobs false",
    "gamemode spectator",
    "tick freeze",
    "tp @s 0.5 40 0.5 0 60",
];

fn height(soil: &Soil) -> i32 {
    match soil {
        Soil::Under => HIGH,
        Soil::Drowned => FIELD - 1,
        Soil::On(_) | Soil::Square(_) => FIELD + 1,
    }
}

fn plant(([x, z], plant, soil): &([i32; 2], &str, Soil)) -> Vec<String> {
    let y = height(soil);
    let feeder = format!(
        r#"setblock {} {y} {z} dispenser[facing=east]{{Items:[{{Slot:0b,id:"minecraft:bone_meal",count:64}},{{Slot:1b,id:"minecraft:bone_meal",count:64}}]}}"#,
        x - 1
    );
    match soil {
        Soil::On(ground) => vec![format!("setblock {x} {FIELD} {z} betterend:{ground}"), feeder, format!("setblock {x} {y} {z} betterend:{plant}")],
        Soil::Square(ground) => {
            vec![fill([*x, FIELD, *z], [x + 1, FIELD, z + 1], &format!("betterend:{ground}")), feeder, fill([*x, y, *z], [x + 1, y, z + 1], &format!("betterend:{plant}"))]
        }
        Soil::Under => vec![format!("setblock {x} {} {z} end_stone", y + 1), feeder, format!("setblock {x} {y} {z} betterend:{plant}")],
        Soil::Drowned => vec![
            // A bed under a lake that stands above the field, in a basin of its own.
            fill([x - 6, FIELD - 2, z - 6], [x + 6, FIELD + 9, z + 6], "end_stone"),
            fill([x - 4, FIELD - 1, z - 4], [x + 4, FIELD + 9, z + 4], "water"),
            feeder,
            format!("setblock {x} {y} {z} betterend:{plant}"),
        ],
    }
}

fn growing(session: &mut Session) {
    session.transcript.confirm_teleports = true;
    session.transcript.scattered_drops = true;
    session.transcript.burst_outcomes = true;
    session.transcript.hide_light = true;
    run(session, GROWING_SETUP);
    burst(session, "plants everything", &PLANTS.iter().flat_map(plant).collect::<Vec<_>>());
    let pulse = |on: &str, ticks: &str| {
        let switches = PLANTS.iter().map(|([x, z], _, soil)| format!("setblock {} {} {z} {on}", x - 1, height(soil) - 1));
        switches.chain([ticks.to_owned()]).collect::<Vec<_>>()
    };
    let (on, off) = (pulse("redstone_block", "tick step 6"), pulse("end_stone", "tick step 1"));
    for _ in 0..PULSES {
        session.burst_ticks("feeds the plants", &packets(&on));
        session.burst_ticks("gets ready to feed them", &packets(&off));
        run(session, &["kill @e[type=item]"]);
    }
}

/// Fabric's light engine drops the light of a section where the last lamp went, ours keeps it as zeroes.
pub fn is_unlit(dimension: &str, _x: i32, _z: i32) -> bool {
    dimension.ends_with("overworld")
}
