//! Better End's End against the modpack's Fabric server: which biome is where, the ground's blocks and the caves.
//!
//! `betterend-end` and `betterend-end-2`: a world from before the mod, whose End the mod's library makes its own at the
//! first start, with a seed each. A data pack takes the decoration out of the End's biomes, so whole chunks are compared.
//! `/locate biome` then looks for each of the mod's biomes.
//!
//! `betterend-islands`: the same in an End of the mod's own floating islands, with the biomes laid out in squares.
//!
//! `betterend-vanilla-end`: the same in an End that is vanilla's, as a world has that was made with vanilla's preset.
//!
//! `betterend-features`: the End with its decoration, of which most is left out by chance. A chunk's neighbours may be
//! decorated in any order, so what is left has to be too sparse to overlap often.
//!
//! `betterend-structures`: the End without its decoration, but with structures, which stand closer together than usual.
//!
//! `betterend-place-structures`: each of the structures placed by command in such an End that has none of its own.
//!
//! `betterend-new-world`: a world that the servers make themselves with the mod's preset. Its End and its overworld have
//! to be stored alike; its Nether stays vanilla's here, which the mod's preset changes on Fabric.

use std::fs;
use std::io::{Read, Write};
use std::net::SocketAddr;
use std::path::Path;
use std::time::Duration;

use calcite_protocol::play;
use calcite_data::packets::play::clientbound as play_out;
use calcite_nbt::{Accounter, Tag, read_named, write_named};
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use serde_json::{Value, json};

use super::join::Session;
use super::pair::Pair;
use super::players::OPERATOR;
use super::regions::{THINNED, UNDECORATED};
use super::scenario::compare_scenarios;
use super::normalize::hex;
use super::waits::STEP;

pub const GROUP: &str = "betterend-end";
pub const GROUP_2: &str = "betterend-end-2";
pub const ISLANDS_GROUP: &str = "betterend-islands";
pub const VANILLA_GROUP: &str = "betterend-vanilla-end";
pub const NEW_GROUP: &str = "betterend-new-world";
pub const FEATURES_GROUP: &str = "betterend-features";
pub const NEW_PROPERTIES: &str = "level-type=wover\\:normal\nlevel-seed=-60221407\ngenerate-structures=false\n";
pub const STRUCTURES_GROUP: &str = "betterend-structures";
pub const PLACE_GROUP: &str = "betterend-place-structures";
pub const GROUPS: [&str; 8] = [GROUP, GROUP_2, ISLANDS_GROUP, VANILLA_GROUP, FEATURES_GROUP, NEW_GROUP, STRUCTURES_GROUP, PLACE_GROUP];
/// The groups that need the End's pillars but nothing else of its decoration.
const PILLAR_GROUPS: [&str; 3] = [super::betterend_rituals::PORTAL_GROUP, super::betterend_world::DRAGON_GROUP, super::betterend_world::SPAWN_GROUP];
const PILLARS: &str = "minecraft:end_spike";
const GENERATORS_FILE: &str = "data/wover-generator.nbt";
const SETTINGS_FILE: &str = "data/minecraft/world_gen_settings.dat";
pub const END: &str = "dimensions/minecraft/the_end";
const SECOND_SEED: i64 = -7_318_403_126_845_119_043;

const BIOMES: &str = "worldgen/biome";
const STRUCTURE_SETS: &str = "data/betterend/worldgen/structure_set";
/// How many chunks apart the structures of a set are at most, for `betterend-structures`, and at least.
const CLOSE: [u64; 2] = [8, 3];
/// What World Weaver adds to the End's biomes when the server starts, whatever their files hold.
const ADDED_FEATURES: [&str; 4] = ["cave_surface_coat", "flavolite_layer", "thallasium_ore", "ender_ore"];
const VANILLA_END: [&str; 5] = ["the_end", "end_barrens", "end_midlands", "end_highlands", "small_end_islands"];

/// The middles of the squares that are generated: on the middle island, at the edge of the ring around it, and beyond.
const SQUARES: [[i32; 2]; 17] = [
    [160, 160],
    [-160, 32],
    [1056, 48],
    [-48, -1072],
    [1280, 1280],
    [-1504, 624],
    [-1184, -1696],
    [2208, -816],
    [512, 2512],
    [-2736, -512],
    [3200, 1904],
    [-3392, 3104],
    [4800, -4000],
    [-6416, -5200],
    [9008, 7008],
    [-15008, 12_016],
    [4000, -4000],
];
const HALF: i32 = 56;
/// One in so many chunks keeps a feature, for `betterend-features`. `PARITY_KEPT` sets another number.
const KEPT: i32 = 12;
const RARITY: &str = "minecraft:rarity_filter";
const SEARCH_LIMIT: Duration = Duration::from_secs(120);

fn biome_files(modpack: &Path) -> Vec<(String, String)> {
    let own = modpack.join("packs/betterend/data/betterend").join(BIOMES);
    let mut files = Vec::new();
    for entry in fs::read_dir(&own).expect("the modpack has Better End's biomes").flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        files.push((format!("betterend/{BIOMES}/{name}"), fs::read_to_string(entry.path()).expect("a biome is readable")));
    }
    let vanilla = calcite_vanilla::Vanilla::locate(Path::new(super::MANIFEST_DIR)).resources().join("data/minecraft").join(BIOMES);
    for name in VANILLA_END {
        let text = fs::read_to_string(vanilla.join(format!("{name}.json"))).expect("vanilla's data has the End's biomes");
        files.push((format!("minecraft/{BIOMES}/{name}.json"), text));
    }
    files
}

/// Makes each feature that the mod's biomes have rarer by the same chance, unless it is rare already.
fn thin_out(modpack: &Path, pack: &Path) {
    let folder = pack.join("data/betterend/worldgen/placed_feature");
    fs::create_dir_all(&folder).expect("writable");
    fs::write(pack.join("pack.mcmeta"), json!({"pack": {"description": "Little decoration in the End", "min_format": 121, "max_format": 9999}}).to_string()).expect("writable");
    let mut names: Vec<String> = ADDED_FEATURES.map(str::to_owned).to_vec();
    for (_, text) in biome_files(modpack) {
        let biome: Value = serde_json::from_str(&text).expect("a biome is JSON");
        let steps = biome["features"].as_array().expect("a biome lists its features by step").clone();
        names.extend(steps.iter().flat_map(|step| step.as_array().expect("a step is a list")).filter_map(|name| Some(name.as_str()?.strip_prefix("betterend:")?.to_owned())));
    }
    names.sort();
    names.dedup();
    let kept = std::env::var("PARITY_KEPT").map_or(KEPT, |kept| kept.parse().expect("a whole number"));
    for name in names {
        let path = modpack.join(format!("packs/betterend/data/betterend/worldgen/placed_feature/{name}.json"));
        let mut placed: Value = serde_json::from_str(&fs::read_to_string(&path).expect("a biome's feature is in the pack")).expect("a feature is JSON");
        let placement = placed["placement"].as_array_mut().expect("a feature lists its placement");
        if placement.iter().all(|modifier| modifier["type"] != RARITY) {
            placement.insert(0, json!({"type": RARITY, "chance": kept}));
            fs::write(folder.join(format!("{name}.json")), placed.to_string()).expect("writable");
        }
    }
}

/// Makes the group's world before either server starts.
pub fn prepare_world(group: &str, world: &Path) {
    let keeps_pillars = PILLAR_GROUPS.contains(&group);
    if !GROUPS.contains(&group) && !keeps_pillars {
        return;
    }
    let modpack = calcite_vanilla::modpack_dir().expect("a Fabric group runs on a modpack build");
    if group == FEATURES_GROUP {
        thin_out(&modpack, &world.join(THINNED));
        return;
    }
    let pack = world.join(UNDECORATED);
    let write = |path: &str, text: String| {
        let target = pack.join(path);
        fs::create_dir_all(target.parent().expect("a pack's file is in the pack")).expect("writable");
        fs::write(target, text).expect("writable");
    };
    write("pack.mcmeta", json!({"pack": {"description": "No decoration in the End", "min_format": 121, "max_format": 9999}}).to_string());
    for (path, text) in biome_files(&modpack) {
        let mut biome: Value = serde_json::from_str(&text).expect("a biome is JSON");
        let steps = biome["features"].as_array().expect("a biome lists its features by step");
        let kept = |step: &Value| step.as_array().expect("a step is a list").iter().filter(|name| keeps_pillars && *name == PILLARS).cloned().collect::<Vec<_>>();
        biome["features"] = json!(steps.iter().map(kept).collect::<Vec<_>>());
        write(&format!("data/{path}"), biome.to_string());
    }
    for name in ADDED_FEATURES {
        let nothing = json!({"feature": {"type": "minecraft:no_op"}, "placement": []});
        write(&format!("data/betterend/worldgen/placed_feature/{name}.json"), nothing.to_string());
    }
    if group == NEW_GROUP {
        for entry in fs::read_dir(world).expect("the world's folder is readable").flatten().filter(|entry| entry.file_name() != "datapacks") {
            let removed = if entry.path().is_dir() { fs::remove_dir_all(entry.path()) } else { fs::remove_file(entry.path()) };
            removed.expect("the world's files are removable");
        }
    }
    if group == GROUP_2 {
        change_settings(world, "seed", Tag::Long(SECOND_SEED));
    }
    if group == STRUCTURES_GROUP {
        change_settings(world, "generate_structures", Tag::Byte(1));
        for (name, set) in closer_structures(&modpack) {
            write(&format!("{STRUCTURE_SETS}/{name}"), set.to_string());
        }
    }
    let text = |value: &str| Tag::String(value.to_owned());
    if group == ISLANDS_GROUP {
        let config = compound([("generator_version", text("paulevs")), ("map_type", text("square"))]);
        choose_end(world, "wover:betterx", compound([("type", text("wover:end_biome_source")), ("seed", Tag::Long(0)), ("config", config)]));
    }
    if group == VANILLA_GROUP {
        choose_end(world, "minecraft:noise", compound([("type", text("minecraft:the_end"))]));
    }
}

fn compound<const N: usize>(members: [(&str, Tag); N]) -> Tag {
    let mut compound = calcite_nbt::Compound::new();
    for (key, value) in members {
        compound.insert(key.to_owned(), value);
    }
    Tag::Compound(compound)
}

/// Writes the file World Weaver keeps a world's generators in.
fn choose_end(world: &Path, generator: &str, source: Tag) {
    let text = |value: &str| Tag::String(value.to_owned());
    let end = compound([("type", text(generator)), ("biome_source", source), ("settings", text("minecraft:end"))]);
    let preset = compound([("dimensions", compound([("minecraft:the_end", end)]))]);
    let Tag::Compound(root) = compound([("create_version", text("26.401.4")), ("modify_version", text("26.401.4")), ("preset", preset)]) else {
        unreachable!("a compound is a compound");
    };
    fs::create_dir_all(world.join("data")).expect("writable");
    write_gzip(&world.join(GENERATORS_FILE), &root);
}

fn write_gzip(path: &Path, root: &calcite_nbt::Compound) {
    let mut written = Vec::new();
    write_named(root, &mut written);
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&written).expect("gzip writes to memory");
    fs::write(path, encoder.finish().expect("gzip finishes")).expect("the file is writable");
}

fn read_gzip(path: &Path) -> calcite_nbt::Compound {
    let mut raw = Vec::new();
    let file = fs::File::open(path).unwrap_or_else(|error| panic!("{} opens: {error}", path.display()));
    GzDecoder::new(file).read_to_end(&mut raw).expect("the file is gzip");
    read_named(&raw, &mut Accounter::unlimited()).expect("the file is NBT")
}

/// The mod's structure sets, with the rarer ones closer together.
fn closer_structures(modpack: &Path) -> Vec<(String, Value)> {
    let sets = fs::read_dir(modpack.join("packs/betterend").join(STRUCTURE_SETS)).expect("the modpack has Better End's structure sets");
    let closer = |entry: fs::DirEntry| {
        let mut set: Value = serde_json::from_str(&fs::read_to_string(entry.path()).expect("a structure set is readable")).expect("a structure set is JSON");
        for (key, most) in ["spacing", "separation"].into_iter().zip(CLOSE) {
            let placement = &mut set["placement"][key];
            *placement = json!(placement.as_u64().expect("a random spread has both distances").min(most));
        }
        (entry.file_name().to_string_lossy().into_owned(), set)
    };
    sets.flatten().map(closer).collect()
}

fn change_settings(world: &Path, key: &str, value: Tag) {
    let path = world.join(SETTINGS_FILE);
    let mut root = read_gzip(&path);
    let Some(Tag::Compound(data)) = root.get_mut("data") else {
        panic!("the generation settings have no data");
    };
    data.insert(key.to_owned(), value);
    write_gzip(&path, &root);
}

/// Generates the squares before anyone joins.
pub fn set_up(pair: &mut Pair) {
    pair.run_console_answered(&["gamerule random_tick_speed 0", "gamerule spawn_mobs false"]);
    for [x, z] in SQUARES {
        let [west, north, east, south] = [x - HALF, z - HALF, x + HALF, z + HALF];
        pair.run_console_answered(&[&format!("execute in minecraft:the_end run forceload add {west} {north} {east} {south}")]);
    }
    for [x, z] in SQUARES {
        for (x, z) in [(x - HALF, z - HALF), (x + HALF, z - HALF), (x - HALF, z + HALF), (x + HALF, z + HALF), (x, z)] {
            pair.run_console_until(&format!("execute in minecraft:the_end if loaded {x} 64 {z}"), "Test passed");
        }
    }
}

/// The mod's structure templates, by the names the game gives them.
fn templates(modpack: &Path) -> Vec<String> {
    let root = modpack.join("packs/betterend/data/betterend/structure");
    let mut folders = vec![root.clone()];
    let mut names = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).expect("the modpack has Better End's templates").flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|extension| extension == "nbt") {
                let name = path.strip_prefix(&root).expect("a template is in its folder").with_extension("");
                names.push(format!("betterend:{}", name.display()));
            }
        }
    }
    names.sort();
    names
}

/// The mod's structures, by name.
fn structures() -> Vec<String> {
    let modpack = calcite_vanilla::modpack_dir().expect("a Fabric group runs on a modpack build");
    let folder = modpack.join("packs/betterend/data/betterend/worldgen/structure");
    let files = fs::read_dir(folder).expect("the modpack has Better End's structures").flatten();
    let mut names: Vec<String> = files.filter_map(|entry| Some(format!("betterend:{}", entry.file_name().to_str()?.strip_suffix(".json")?))).collect();
    names.sort();
    names
}

/// Reads every template of the mod before any structure needs one. They are from an older version, so the game upgrades
/// each when it reads it, and a thread that waits for that may begin another structure and read a second template inside
/// the first, which Java refuses: Fabric's generation then hangs. The place is loaded and what is one further isn't, so
/// nothing is built.
pub fn read_templates(pair: &mut Pair) {
    let modpack = calcite_vanilla::modpack_dir().expect("a Fabric group runs on a modpack build");
    pair.run_console_answered(&["execute in minecraft:overworld run forceload add 0 0"]);
    pair.run_console_until("execute in minecraft:overworld if block 47 100 47 air", "Test passed");
    for template in templates(&modpack) {
        pair.run_console_answered(&[&format!("execute in minecraft:overworld run place template {template} 47 100 47")]);
    }
    pair.run_console_answered(&["execute in minecraft:overworld run forceload remove 0 0"]);
}

/// Compares the generators the servers stored of the world: what the library holds it to, and its own settings.
pub fn compare_generators(vanilla: &Path, ours: &Path) -> Vec<String> {
    let mut failures = Vec::new();
    for (file, holder) in [(GENERATORS_FILE, "preset"), (SETTINGS_FILE, "data")] {
        let [theirs, ours] = [vanilla, ours].map(|dir| read_gzip(&dir.join("world").join(file)));
        let of = |root: &calcite_nbt::Compound, name: &str| root.compound(holder).and_then(|held| held.compound("dimensions")).and_then(|all| all.get(name)).cloned();
        for name in ["minecraft:overworld", "minecraft:the_end"] {
            let [theirs, ours] = [&theirs, &ours].map(|root| of(root, name));
            if theirs != ours {
                failures.push(format!("{file} {name}: Fabric has {theirs:?}, ours {ours:?}"));
            }
        }
    }
    failures
}

pub fn compare(fabric: SocketAddr, ours: SocketAddr, group: &str) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), group, &[(OPERATOR, locate)])
}

fn is_chat(entry: &str) -> bool {
    entry.starts_with(&hex(&[play_out::SYSTEM_CHAT as u8]))
}

fn locate(session: &mut Session) {
    // A search that finds nothing takes Fabric longer than a command's answer usually does.
    let mut search = |from: &str, biome: &str| {
        let command = format!("execute in minecraft:the_end positioned {from} run locate biome {biome}");
        session.awaiting_up_to(&format!("/{command}"), &[play::chat_command(&command)], is_chat, STEP, SEARCH_LIMIT);
    };
    for name in calcite_worldgen::biome::biome_names().iter().filter(|name| name.starts_with("betterend:")) {
        search("1200 64 1200", name);
    }
    for name in VANILLA_END {
        search("-1200 64 900", &format!("minecraft:{name}"));
    }
    search("1200 40 -1200", "#betterend:is_end_cave");
}

pub fn compare_structures(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), STRUCTURES_GROUP, &[(OPERATOR, locate_structures)])
}

fn locate_structures(session: &mut Session) {
    for name in structures() {
        let command = format!("execute in minecraft:the_end positioned 1200 64 1200 run locate structure {name}");
        session.awaiting_up_to(&format!("/{command}"), &[play::chat_command(&command)], is_chat, STEP, SEARCH_LIMIT);
    }
}

/// Where `betterend-place-structures` puts each structure: in the middles of squares that are 16 chunks wide.
const PLACE_SQUARES: [[i32; 2]; 5] = [[1280, 1280], [-1504, 624], [2208, -816], [-1184, -1696], [-160, 160]];
const PLACE_HALF: i32 = 128;
/// How far apart the structures of a square are.
const PLACE_STEP: i32 = 48;
const PLACE_SETUP: &[&str] = &["gamerule random_tick_speed 0", "gamerule spawn_mobs false", "gamerule block_drops false", "tick freeze"];

/// Generates the squares, whose ground has neither decoration nor structures, before anyone joins.
///
/// Also the world's middle: a big shape that goes over a barrel makes Fabric tell its neighbours there, as the mod hands
/// the chunk a place within it, and that loads the middle chunk.
pub fn set_up_squares(pair: &mut Pair) {
    pair.run_console_answered(PLACE_SETUP);
    pair.run_console_answered(&["execute in minecraft:the_end run forceload add 0 0"]);
    for [x, z] in PLACE_SQUARES {
        let [west, north, east, south] = [x - PLACE_HALF, z - PLACE_HALF, x + PLACE_HALF - 1, z + PLACE_HALF - 1];
        pair.run_console_answered(&[&format!("execute in minecraft:the_end run forceload add {west} {north} {east} {south}")]);
        for (x, z) in [(west, north), (east, north), (west, south), (east, south), (x, z)] {
            pair.run_console_until(&format!("execute in minecraft:the_end if loaded {x} 64 {z}"), "Test passed");
        }
    }
}

pub fn compare_placed(fabric: SocketAddr, ours: SocketAddr) -> Vec<String> {
    compare_scenarios((fabric, None), (ours, None), PLACE_GROUP, &[(OPERATOR, place_structures)])
}

/// The ice star of the second square reaches below the world, where Fabric's command breaks off halfway: the mod writes
/// straight into the chunk, which only refuses such a block while it is being generated.
const TOO_LOW: (usize, &str) = (1, "betterend:giant_ice_star");

/// Every structure once in each square, where they build over each other.
fn place_structures(session: &mut Session) {
    let names = structures();
    for (turn, [x, z]) in PLACE_SQUARES.into_iter().enumerate() {
        for (index, name) in names.iter().enumerate().filter(|(_, name)| (turn, name.as_str()) != TOO_LOW) {
            let spot = (index + turn * 7) as i32;
            let [x, z] = [x + (spot % 3 - 1) * PLACE_STEP, z + (spot / 3 % 3 - 1) * PLACE_STEP];
            // Freezing also puts the levels' shared random back to its start, so that no structure depends on those before it.
            session.awaiting_up_to("/tick freeze", &[play::chat_command("tick freeze")], is_chat, STEP, SEARCH_LIMIT);
            let command = format!("execute in minecraft:the_end run place structure {name} {x} 64 {z}");
            session.awaiting_up_to(&format!("/{command}"), &[play::chat_command(&command)], is_chat, STEP, SEARCH_LIMIT);
        }
    }
}
