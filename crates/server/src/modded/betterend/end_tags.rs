//! World Weaver's `BiomeRepairHelper`: as the dimensions load, every biome its End can have joins the highlands' tag. A
//! reload reads the tags again and leaves them as the data packs have them.

use calcite_data::TagSet;

const BIOMES: &str = "minecraft:worldgen/biome";
const HIGHLANDS: &str = "wunder:is_end/highland";
/// The tags `WoverEndBiomeSource` takes biomes from, in its order.
const END: [&str; 6] = [
    "wunder:is_end/center",
    "wunder:is_end/barrens",
    "wunder:is_end/small_island",
    HIGHLANDS,
    "wunder:is_end/midland",
    "minecraft:is_end",
];

pub fn add_end_biomes(tags: &mut TagSet) {
    let end: Vec<u32> = END.iter().filter_map(|tag| tags.get(BIOMES, tag)).flatten().copied().collect();
    tags.extend(BIOMES, HIGHLANDS, &end);
}
