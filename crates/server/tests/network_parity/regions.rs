use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use calcite_nbt::{Compound, Tag};
use calcite_world::ChunkStorage;

use super::saved::{difference, dump};

const DIMENSIONS: &str = "dimensions";
const REGION_CHUNKS: i32 = 32;
const MASKED: [&str; 2] = ["LastUpdate", "InhabitedTime"];
const SHOWN: usize = 3;
/// The data pack that takes a dimension's decoration out, so that every block has to match.
pub const UNDECORATED: &str = "datapacks/undecorated";
/// Better End's structures whose draws follow from what the next chunk already holds, so that two runs of Fabric differ
/// where they go over a chunk's edge: a portal's ruins wear down and a cave's crystals grow by the blocks around them.
const BY_NEIGHBOURS: [&str; 2] = ["betterend:eternal_portal", "betterend:sulphuric_cave"];
/// How many chunks of a world may differ for that. Two runs of Fabric had four.
const BY_NEIGHBOURS_CHUNKS: usize = 12;
const FULL: &str = "minecraft:full";
/// How many blocks of a generated chunk the order its neighbours were decorated in may change.
/// Loading the same chunks in the opposite order changed 259 in one of Calcite's own.
const DECORATION_DIFFERENCES: usize = 512;
/// A world with this data pack has big features that meet across chunks: there, one chunk in this many may differ however much.
pub const THINNED: &str = "datapacks/thinned";
const MEETING_CHUNKS: usize = 50;
/// The block entity of a flower, which goes where decoration puts the flower.
const DECORATIONS: &str = "aether:flower";
const EXACT_STATUSES: [&str; 6] = [
    "minecraft:structure_starts",
    "minecraft:structure_references",
    "minecraft:biomes",
    "minecraft:noise",
    "minecraft:surface",
    "minecraft:carvers",
];
const BEFORE_TERRAIN: [&str; 4] = ["minecraft:structure_starts", "minecraft:structure_references", "minecraft:noise_biomes", "minecraft:biomes"];
const WORLDGEN_HEIGHTMAPS: [&str; 2] = ["WORLD_SURFACE_WG", "OCEAN_FLOOR_WG"];
const DECORATED_STATUSES: [&str; 4] = ["minecraft:features", "minecraft:initialize_light", "minecraft:light", "minecraft:spawn"];

#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq)]
pub enum View {
    Saved,
    Generated,
    Decorated,
}

pub fn compare(vanilla: &Path, ours: &Path, view: View, unlit: Option<fn(&str, i32, i32) -> bool>, (generated, lucky): (Option<&str>, Option<fn(&str, i32, i32) -> bool>)) -> Vec<String> {
    let mut failures = Vec::new();
    for dimension in dimension_folders(&[vanilla, ours]) {
        let dimension = dimension.as_str();
        let undecorated = vanilla.join("world").join(UNDECORATED).exists();
        let thinned = vanilla.join("world").join(THINNED).exists();
        let natural = view != View::Saved;
        let view = if generated == Some(dimension) { View::Generated } else { view };
        let noise = view != View::Saved;
        let folder = |root: &Path| root.join("world").join(dimension).join("region");
        let (vanilla_dir, our_dir) = (folder(vanilla), folder(ours));
        let regions: BTreeSet<(i32, i32)> = regions(&vanilla_dir).into_iter().chain(regions(&our_dir)).collect();
        let mut vanilla_storage = ChunkStorage::new(vanilla_dir);
        let mut our_storage = ChunkStorage::new(our_dir);
        let mut differing = Vec::new();
        let mut structures = [0; 2];
        let mut structure_kinds: BTreeMap<String, usize> = BTreeMap::new();
        let mut decorated = [0; 3];
        let mut kept = [0; 2];
        let mut by_neighbours = 0;
        let mut seen_kinds: [BTreeSet<String>; 2] = Default::default();
        for (region_x, region_z) in regions {
            for local in 0..REGION_CHUNKS * REGION_CHUNKS {
                let x = region_x * REGION_CHUNKS + local % REGION_CHUNKS;
                let z = region_z * REGION_CHUNKS + local / REGION_CHUNKS;
                let lightless = unlit.is_some_and(|unlit| unlit(dimension, x, z));
                let [vanilla_chunk, our_chunk] = [vanilla_storage.read(x, z), our_storage.read(x, z)].map(|read| read.map(|chunk| chunk.map(without_smelting)));
                if generated == Some(dimension)
                    && let (Ok(Some(left)), Ok(Some(right))) = (&vanilla_chunk, &our_chunk)
                    && [left, right].iter().all(|chunk| chunk.string("status") == Some(FULL))
                {
                    let changes = block_changes([x, z], left, right);
                    let count = changes.len();
                    decorated = [decorated[0] + 1, decorated[1] + usize::from(count > 0), decorated[2] + count];
                    let varies = undecorated && count > 0 && has_reference(left, &BY_NEIGHBOURS);
                    by_neighbours += usize::from(varies);
                    let allowed = if varies { usize::MAX } else if undecorated { 0 } else if thinned { usize::MAX } else { DECORATION_DIFFERENCES };
                    if count > allowed {
                        failures.push(format!("{dimension} chunk {x},{z}: {count} blocks differ"));
                        failures.extend(described(&changes));
                    }
                    for (seen, holder) in seen_kinds.iter_mut().zip(["block_states", "biomes"]) {
                        seen.extend(palette_names(left, holder));
                    }
                    // Where the blocks may differ, only a block entity whose block is the same on both sides says anything.
                    let moved = if thinned || varies { changes.into_iter().map(|(place, _)| place).collect() } else { BTreeSet::new() };
                    let [vanilla_kept, ours_kept] = [left, right].map(|chunk| block_entities(chunk, &moved));
                    kept = [kept[0] + vanilla_kept.len(), kept[1] + ours_kept.len()];
                    if vanilla_kept != ours_kept {
                        failures.push(format!("{dimension} chunk {x},{z}: block entities differ:\n  vanilla {vanilla_kept:?}\n  ours    {ours_kept:?}"));
                    }
                }
                let lucky = lucky.is_some_and(|lucky| lucky(dimension, x, z));
                let seen = |read| {
                    let chunk = normalized(read);
                    let chunk = if lucky { chunk.map(|chunk| chunk.map(|chunk| without_light(generated_view(chunk, View::Generated)))) } else { chunk };
                    let chunk = if noise { chunk.map(|chunk| chunk.map(|chunk| generated_view(chunk, view))) } else { chunk };
                    let chunk = if generated == Some(dimension) { chunk.map(|chunk| chunk.map(|chunk| with_sorted_voxels(with_sorted_tunnels(without_early_heightmaps(chunk))))) } else { chunk };
                    if lightless { chunk.map(|chunk| chunk.map(without_light)) } else { chunk }
                };
                let left = seen(vanilla_chunk);
                let right = seen(our_chunk);
                if let Ok(Some(chunk)) = &left {
                    count_structures(chunk, &mut structures);
                    if let Some(starts) = chunk.compound("structures").and_then(|structures| structures.compound("starts")) {
                        for (name, _) in starts.iter() {
                            *structure_kinds.entry(name.to_owned()).or_insert(0) += 1;
                        }
                    }
                }
                if left != right {
                    let mut paths = Vec::new();
                    differences("", &left, &right, &mut paths);
                    differing.push((x, z, left, right, paths));
                }
            }
        }
        if noise && structures != [0; 2] {
            println!("{dimension}: {} structure starts and {} chunks with references compared", structures[0], structures[1]);
            println!("  of {} kinds: {structure_kinds:?}", structure_kinds.len());
        }
        if by_neighbours > BY_NEIGHBOURS_CHUNKS {
            failures.push(format!("{dimension}: {by_neighbours} chunks differ where a structure goes by its neighbours"));
        }
        if decorated[0] > 0 {
            println!("{dimension}: {} full chunks compared, {} of them differ in {} blocks; {} block entities against {}", decorated[0], decorated[1], decorated[2], kept[0], kept[1]);
            if thinned && decorated[1] * MEETING_CHUNKS > decorated[0] {
                failures.push(format!("{dimension}: {} of {} chunks differ", decorated[1], decorated[0]));
            }
            let [blocks, biomes] = &seen_kinds;
            println!("  with {} kinds of blocks and {} biomes: {biomes:?}, {blocks:?}", blocks.len(), biomes.len());
        }
        // A natural world without anything to compare is a scene that missed what it was made for.
        if natural && generated == Some(dimension) && kept[0] == 0 && !undecorated {
            failures.push(format!("{dimension}: no block entities to compare"));
        }
        if differing.is_empty() {
            continue;
        }
        failures.push(format!("{dimension}: {} saved chunks differ", differing.len()));
        for (x, z, _, _, paths) in &differing {
            failures.push(format!("{dimension} chunk {x},{z}: {}", paths.join(", ")));
        }
        for (x, z, left, right, _) in differing.iter().take(SHOWN) {
            let dump = |side: &Result<Option<Compound>, String>| {
                let mut out = String::new();
                match side {
                    Ok(Some(chunk)) => dump(&Tag::Compound(chunk.clone()), "", 0, false, &[], &mut out),
                    other => out.push_str(&format!("{other:?}
")),
                }
                out
            };
            failures.push(difference(&format!("{dimension} chunk {x},{z}"), &dump(left), &dump(right)));
            if let (Ok(Some(left)), Ok(Some(right))) = (left, right) {
                failures.extend(described(&block_changes([*x, *z], left, right)));
            }
        }
    }
    failures
}

fn dimension_folders(servers: &[&Path]) -> BTreeSet<String> {
    let mut folders = BTreeSet::new();
    for server in servers {
        let Ok(namespaces) = fs::read_dir(server.join("world").join(DIMENSIONS)) else {
            continue;
        };
        for namespace in namespaces.flatten() {
            let Ok(dimensions) = fs::read_dir(namespace.path()) else {
                continue;
            };
            for dimension in dimensions.flatten() {
                folders.insert(format!("{DIMENSIONS}/{}/{}", namespace.file_name().to_string_lossy(), dimension.file_name().to_string_lossy()));
            }
        }
    }
    folders
}

fn differences(path: &str, left: &Result<Option<Compound>, String>, right: &Result<Option<Compound>, String>, out: &mut Vec<String>) {
    match (left, right) {
        (Ok(Some(left)), Ok(Some(right))) => compound_differences(path, left, right, out),
        (left, right) => out.push(format!("vanilla {} but ours {}", presence(left), presence(right))),
    }
}

fn presence(side: &Result<Option<Compound>, String>) -> String {
    match side {
        Ok(Some(_)) => "has the chunk".to_owned(),
        Ok(None) => "has no chunk".to_owned(),
        Err(error) => format!("is unreadable ({error})"),
    }
}

fn compound_differences(path: &str, left: &Compound, right: &Compound, out: &mut Vec<String>) {
    let keys: BTreeSet<&str> = left.iter().chain(right.iter()).map(|(key, _)| key).collect();
    for key in keys {
        let inner = if path.is_empty() { key.to_owned() } else { format!("{path}.{key}") };
        match (left.get(key), right.get(key)) {
            (Some(a), Some(b)) => tag_differences(&inner, a, b, out),
            (Some(_), None) => out.push(format!("{inner} only in vanilla")),
            (None, Some(_)) => out.push(format!("{inner} only in ours")),
            (None, None) => {}
        }
    }
}

fn tag_differences(path: &str, left: &Tag, right: &Tag, out: &mut Vec<String>) {
    match (left, right) {
        (Tag::Compound(a), Tag::Compound(b)) => compound_differences(path, a, b, out),
        (Tag::List(a), Tag::List(b)) if keyed_by_y(a) && keyed_by_y(b) => {
            let ys: BTreeSet<i8> = a.iter().chain(b).filter_map(section_y).collect();
            for y in ys {
                let find = |list: &[Tag]| list.iter().find(|element| section_y(element) == Some(y)).cloned();
                let inner = format!("{path}[Y={y}]");
                match (find(a), find(b)) {
                    (Some(a), Some(b)) => tag_differences(&inner, &a, &b, out),
                    (Some(_), None) => out.push(format!("{inner} only in vanilla")),
                    (None, Some(_)) => out.push(format!("{inner} only in ours")),
                    (None, None) => {}
                }
            }
        }
        (Tag::List(a), Tag::List(b)) if a.len() == b.len() => {
            for (index, (a, b)) in a.iter().zip(b).enumerate() {
                tag_differences(&format!("{path}[{index}]"), a, b, out);
            }
        }
        (a @ (Tag::List(_) | Tag::Compound(_)), b) | (a, b @ (Tag::List(_) | Tag::Compound(_))) if a != b => out.push(format!("{path} differs")),
        (a, b) if a != b => out.push(format!("{path} differs: vanilla {a:?}, ours {b:?}")),
        _ => {}
    }
}

fn keyed_by_y(list: &[Tag]) -> bool {
    !list.is_empty() && list.iter().all(|element| section_y(element).is_some())
}

fn section_y(tag: &Tag) -> Option<i8> {
    match tag {
        Tag::Compound(compound) => compound.byte("Y"),
        _ => None,
    }
}

fn count_structures(chunk: &Compound, [starts, referencing]: &mut [usize; 2]) {
    let Some(structures) = chunk.compound("structures") else {
        return;
    };
    *starts += structures.compound("starts").map_or(0, Compound::len);
    *referencing += usize::from(structures.compound("References").is_some_and(|references| !references.is_empty()));
}

/// A chunk nobody waits for any more is saved midway: it has the noise step's heightmaps or not, by chance.
fn without_early_heightmaps(mut chunk: Compound) -> Compound {
    if chunk.string("status").is_some_and(|status| EXACT_STATUSES.contains(&status)) {
        chunk.remove("Heightmaps");
    }
    chunk
}

const TUNNEL: &str = "aether:bronze_dungeon/square_tunnel";

/// `BronzeDungeonBuilder` keeps the tunnels between its rooms by the identity of their pieces, so their order differs
/// between two runs of the same server. The rooms are saved in a fixed order.
fn with_sorted_tunnels(mut chunk: Compound) -> Compound {
    if let Some(Tag::Compound(structures)) = chunk.get_mut("structures")
        && let Some(Tag::Compound(starts)) = structures.get_mut("starts")
        && let Some(Tag::Compound(dungeon)) = starts.get_mut("aether:bronze_dungeon")
        && let Some(Tag::List(pieces)) = dungeon.get_mut("Children")
    {
        let tunnel = |piece: &Tag| matches!(piece, Tag::Compound(piece) if piece.string("Template") == Some(TUNNEL));
        let mut tunnels: Vec<Tag> = pieces.iter().filter(|piece| tunnel(piece)).cloned().collect();
        tunnels.sort_by_cached_key(Tag::to_string);
        for (place, sorted) in pieces.iter_mut().filter(|piece| tunnel(piece)).zip(tunnels) {
            *place = sorted;
        }
    }
    chunk
}

/// Better End's ice stars keep their blocks in a `HashMap`, where Java orders the few of a full bucket with equal hashes
/// by the identity of their positions, which differs between two runs of the same server.
fn with_sorted_voxels(mut chunk: Compound) -> Compound {
    if let Some(Tag::Compound(structures)) = chunk.get_mut("structures")
        && let Some(Tag::Compound(starts)) = structures.get_mut("starts")
        && let Some(Tag::Compound(star)) = starts.get_mut("betterend:giant_ice_star")
        && let Some(Tag::List(pieces)) = star.get_mut("Children")
    {
        for piece in pieces {
            let Tag::Compound(piece) = piece else { continue };
            let Some(Tag::Compound(world)) = piece.get_mut("world") else { continue };
            let Some(Tag::List(parts)) = world.get_mut("parts") else { continue };
            for part in parts {
                if let Tag::Compound(part) = part
                    && let Some(Tag::IntArray(blocks)) = part.get_mut("packed")
                {
                    blocks.sort_unstable();
                }
            }
        }
    }
    chunk
}

fn generated_view(mut chunk: Compound, view: View) -> Compound {
    let status = chunk.string("status").unwrap_or_default();
    if EXACT_STATUSES.contains(&status) {
        return chunk;
    }
    let blocks = view == View::Decorated && DECORATED_STATUSES.contains(&status);
    let mut kept = Compound::new();
    let decorated: &[&str] = if blocks { &["block_entities"] } else { &[] };
    for &key in ["status", "xPos", "yPos", "zPos", "structures"].iter().chain(decorated) {
        if let Some(value) = chunk.get(key) {
            kept.insert(key.to_owned(), value.clone());
        }
    }
    if let Some(Tag::Compound(heightmaps)) = chunk.get("Heightmaps") {
        let mut worldgen = Compound::new();
        for key in WORLDGEN_HEIGHTMAPS {
            if let Some(value) = heightmaps.get(key) {
                worldgen.insert(key.to_owned(), value.clone());
            }
        }
        kept.insert("Heightmaps".to_owned(), Tag::Compound(worldgen));
    }
    if let Some(Tag::List(sections)) = chunk.get_mut("sections") {
        let biomes = sections
            .iter()
            .filter_map(|section| match section {
                Tag::Compound(section) => {
                    let mut only = Compound::new();
                    only.insert("Y".to_owned(), section.get("Y")?.clone());
                    only.insert("biomes".to_owned(), section.get("biomes")?.clone());
                    if blocks && let Some(states) = section.get("block_states") {
                        only.insert("block_states".to_owned(), states.clone());
                    }
                    Some(Tag::Compound(only))
                }
                _ => None,
            })
            .collect();
        kept.insert("sections".to_owned(), Tag::List(biomes));
    }
    kept
}

fn without_light(mut chunk: Compound) -> Compound {
    if let Some(Tag::List(sections)) = chunk.get_mut("sections") {
        for section in sections.iter_mut() {
            if let Tag::Compound(section) = section {
                section.remove("SkyLight");
                section.remove("BlockLight");
            }
        }
        sections.retain(|section| !matches!(section, Tag::Compound(section) if section.len() == 1));
    }
    chunk
}

fn regions(dir: &Path) -> Vec<(i32, i32)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let coordinates = name.strip_prefix("r.")?.strip_suffix(".mca")?;
            let (x, z) = coordinates.split_once('.')?;
            Some((x.parse().ok()?, z.parse().ok()?))
        })
        .collect()
}

/// Better End's smelter does not smelt here yet, and so does not save how far it is.
fn without_smelting(mut chunk: Compound) -> Compound {
    if let Some(Tag::List(entities)) = chunk.get_mut("block_entities") {
        for entity in entities {
            if let Tag::Compound(entity) = entity
                && entity.string("id") == Some("betterend:end_stone_smelter")
            {
                for key in ["BurnTime", "FuelTime", "SmeltTime", "SmeltTimeTotal", "RecipesUsed"] {
                    entity.remove(key);
                }
            }
        }
    }
    chunk
}

fn normalized(read: Result<Option<Compound>, String>) -> Result<Option<Compound>, String> {
    read.map(|chunk| {
        chunk.map(|mut chunk| {
            for key in MASKED {
                if chunk.get(key).is_some() {
                    chunk.insert(key.to_owned(), Tag::Long(0));
                }
            }
            let below_world = chunk.int("yPos").map(|y| y - 1);
            if let Some(Tag::List(sections)) = chunk.get_mut("sections") {
                sections.retain(|section| !is_dark_layer_below_world(section, below_world));
            }
            drop_empty_early_heightmaps(&mut chunk);
            chunk
        })
    })
}

/// Reading a chunk without terrain back from disk gives it empty worldgen heightmaps, so they only tell whether it was
/// unloaded in between. That varies between two runs of vanilla.
fn drop_empty_early_heightmaps(chunk: &mut Compound) {
    if !chunk.string("status").is_some_and(|status| BEFORE_TERRAIN.contains(&status)) {
        return;
    }
    if let Some(Tag::Compound(heightmaps)) = chunk.get_mut("Heightmaps") {
        for key in WORLDGEN_HEIGHTMAPS {
            if heightmaps.long_array(key).is_some_and(|heights| heights.iter().all(|&height| height == 0)) {
                heightmaps.remove(key);
            }
        }
    }
}

fn is_dark_layer_below_world(section: &Tag, below_world: Option<i32>) -> bool {
    let Tag::Compound(section) = section else {
        return false;
    };
    section.len() == 2
        && section.byte("Y").map(i32::from) == below_world
        && section.byte_array("SkyLight").is_some_and(|light| light.iter().all(|&level| level == 0))
}

const GATEWAY: &str = "minecraft:end_gateway";
const SHOWN_BLOCKS: usize = 12;
const SECTION_BLOCKS: usize = 4096;

/// The block entities of a chunk in the order of their places, without how long a gateway has been ticking, and without
/// those at the places left out.
fn block_entities(chunk: &Compound, left_out: &BTreeSet<[i32; 3]>) -> Vec<String> {
    let place = |entity: &Compound| ["x", "y", "z"].map(|axis| entity.int(axis).unwrap_or_default());
    let listed = chunk.list("block_entities").into_iter().flatten();
    let listed = listed.filter(|entity| !matches!(entity, Tag::Compound(entity) if left_out.contains(&place(entity))));
    let mut entities: Vec<String> = listed
        .filter_map(|entity| match entity {
            Tag::Compound(entity) if entity.string("id") == Some(DECORATIONS) => None,
            Tag::Compound(entity) if entity.string("id") == Some(GATEWAY) => {
                let mut entity = entity.clone();
                entity.remove("Age");
                Some(Tag::Compound(entity).to_string())
            }
            entity => Some(entity.to_string()),
        })
        .collect();
    entities.sort_unstable();
    entities
}

/// Whether one of the structures reaches into the chunk.
fn has_reference(chunk: &Compound, names: &[&str]) -> bool {
    let references = chunk.compound("structures").and_then(|structures| structures.compound("References"));
    references.is_some_and(|references| names.iter().any(|name| references.long_array(name).is_some_and(|starts| !starts.is_empty())))
}

/// The names in a chunk's palettes, of its blocks or its biomes.
fn palette_names(chunk: &Compound, holder: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for section in chunk.list("sections").into_iter().flatten() {
        let Tag::Compound(section) = section else {
            continue;
        };
        for entry in section.compound(holder).and_then(|states| states.list("palette")).into_iter().flatten() {
            match entry {
                Tag::String(name) => names.insert(name.clone()),
                Tag::Compound(state) => names.insert(state.string("Name").unwrap_or_default().to_owned()),
                _ => false,
            };
        }
    }
    names
}

fn described(changes: &[([i32; 3], [String; 2])]) -> impl Iterator<Item = String> {
    changes.iter().take(SHOWN_BLOCKS).map(|(place, [vanilla, ours])| format!("  block {place:?} vanilla {vanilla} ours {ours}"))
}

/// The places where the blocks of a chunk differ, with both blocks.
fn block_changes([x, z]: [i32; 2], left: &Compound, right: &Compound) -> Vec<([i32; 3], [String; 2])> {
    let (Some(left), Some(right)) = (left.list("sections"), right.list("sections")) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for section in left {
        let Some(y) = section_y(section) else {
            continue;
        };
        let other = right.iter().find(|other| section_y(other) == Some(y));
        let (Some(vanilla), Some(ours)) = (section_blocks(section), other.and_then(section_blocks)) else {
            continue;
        };
        for index in 0..SECTION_BLOCKS {
            if vanilla[index] != ours[index] {
                let position = [(x << 4) + (index & 15) as i32, i32::from(y) * 16 + (index >> 8) as i32, (z << 4) + (index >> 4 & 15) as i32];
                out.push((position, [vanilla[index].clone(), ours[index].clone()]));
            }
        }
    }
    out
}

fn section_blocks(section: &Tag) -> Option<Vec<String>> {
    let Tag::Compound(section) = section else {
        return None;
    };
    let states = section.compound("block_states")?;
    let palette: Vec<String> = states.list("palette")?.iter().map(Tag::to_string).collect();
    let Some(data) = states.long_array("data") else {
        return Some(vec![palette.first()?.clone(); SECTION_BLOCKS]);
    };
    let bits = (usize::BITS - (palette.len() - 1).leading_zeros()).max(4) as usize;
    let per_long = 64 / bits;
    let mask = (1u64 << bits) - 1;
    (0..SECTION_BLOCKS)
        .map(|index| {
            let long = *data.get(index / per_long)? as u64;
            let value = (long >> (index % per_long * bits)) & mask;
            palette.get(value as usize).cloned()
        })
        .collect()
}
