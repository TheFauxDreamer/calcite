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
use super::scenario::compare_scenarios;
use super::normalize::hex;
use super::waits::STEP;

pub const GROUP: &str = "betterend-end";
pub const GROUP_2: &str = "betterend-end-2";
pub const ISLANDS_GROUP: &str = "betterend-islands";
pub const VANILLA_GROUP: &str = "betterend-vanilla-end";
pub const NEW_GROUP: &str = "betterend-new-world";
pub const NEW_PROPERTIES: &str = "level-type=wover\\:normal\nlevel-seed=-60221407\ngenerate-structures=false\n";
pub const GROUPS: [&str; 5] = [GROUP, GROUP_2, ISLANDS_GROUP, VANILLA_GROUP, NEW_GROUP];
const GENERATORS_FILE: &str = "data/wover-generator.nbt";
const SETTINGS_FILE: &str = "data/minecraft/world_gen_settings.dat";
pub const END: &str = "dimensions/minecraft/the_end";
const SECOND_SEED: i64 = -7_318_403_126_845_119_043;

const BIOMES: &str = "worldgen/biome";
/// What World Weaver adds to the End's biomes when the server starts, whatever their files hold.
const ADDED_FEATURES: [&str; 4] = ["cave_surface_coat", "flavolite_layer", "thallasium_ore", "ender_ore"];
const VANILLA_END: [&str; 5] = ["the_end", "end_barrens", "end_midlands", "end_highlands", "small_end_islands"];

/// The middles of the squares that are generated: on the middle island, at the edge of the ring around it, and beyond.
const SQUARES: [[i32; 2]; 16] = [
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
];
const HALF: i32 = 56;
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

/// Makes the group's world before either server starts.
pub fn prepare_world(group: &str, world: &Path) {
    if !GROUPS.contains(&group) {
        return;
    }
    let modpack = calcite_vanilla::modpack_dir().expect("a Fabric group runs on a modpack build");
    let pack = world.join("datapacks/undecorated");
    let write = |path: &str, text: String| {
        let target = pack.join(path);
        fs::create_dir_all(target.parent().expect("a pack's file is in the pack")).expect("writable");
        fs::write(target, text).expect("writable");
    };
    write("pack.mcmeta", json!({"pack": {"description": "No decoration in the End", "min_format": 121, "max_format": 9999}}).to_string());
    for (path, text) in biome_files(&modpack) {
        let mut biome: Value = serde_json::from_str(&text).expect("a biome is JSON");
        biome["features"] = json!([]);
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
        reseed(world, SECOND_SEED);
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

fn reseed(world: &Path, seed: i64) {
    let path = world.join(SETTINGS_FILE);
    let mut root = read_gzip(&path);
    let Some(Tag::Compound(data)) = root.get_mut("data") else {
        panic!("the generation settings have no data");
    };
    data.insert("seed".to_owned(), Tag::Long(seed));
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
