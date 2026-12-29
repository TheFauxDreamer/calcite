use super::attribute_values::{MOB_CATEGORIES, SPAWNERS};
use super::checked::Checked;
use super::features::PLACED_FEATURE;
use super::height_providers::HEIGHT_PROVIDER;
use super::placements::HEIGHTMAP;
use super::processors::PROCESSOR_LIST;
use super::state_providers::BLOCK_STATE_PROVIDER;
use super::pools::{LIQUID_SETTINGS, POOL_ALIAS, TEMPLATE_POOL};
use crate::schema::{
    Dispatch, Field, INT, Kinds, NON_NEGATIVE_INT, POSITIVE_FLOAT, Preset, Schema, case, codec_float_range, codec_int_range, defaulted, holder, inline, int_range,
    lenient, list, non_empty_list, optional, required,
};
use crate::value::Value;

pub const STRUCTURE_REGISTRY: &str = "minecraft:worldgen/structure";
pub const BIOMES: Schema = Schema::HolderSet("minecraft:worldgen/biome");
pub const STEPS: Schema = Schema::Enum(&[
    "raw_generation",
    "lakes",
    "local_modifications",
    "underground_structures",
    "surface_structures",
    "strongholds",
    "underground_ores",
    "underground_decoration",
    "fluid_springs",
    "vegetal_decoration",
    "top_layer_modification",
]);
const TERRAIN_ADJUSTMENTS: Schema = Schema::Enum(&["none", "bury", "beard_thin", "beard_box", "encapsulate"]);
const BOUNDING_BOXES: Schema = Schema::Enum(&["piece", "full"]);
const UNIT_FLOAT: Schema = codec_float_range(0.0, 1.0);
const MAX_HORIZONTAL: i32 = 128;
const TERRAIN_EDGE: i32 = 12;
const Y_SIZE: i32 = 4064;

pub static STRUCTURE: Schema = holder(STRUCTURE_REGISTRY, &STRUCTURE_DIRECT);

static SPAWN_OVERRIDE: Schema = Schema::Record(&[required("bounding_box", &BOUNDING_BOXES), required("spawns", &SPAWNERS)]);

pub static SETTINGS: Schema = Schema::Record(&[
    required("biomes", &BIOMES),
    required("spawn_overrides", &Schema::Map(&MOB_CATEGORIES, &SPAWN_OVERRIDE)),
    required("step", &STEPS),
    defaulted("terrain_adaptation", &TERRAIN_ADJUSTMENTS, Preset::Str("none")),
]);

static SIMPLE: Schema = Schema::Record(&[inline(&SETTINGS)]);

static FULL_DISTANCE: Schema = Schema::Record(&[
    required("horizontal", &codec_int_range(1, MAX_HORIZONTAL)),
    defaulted("vertical", &int_range(1, Y_SIZE), Preset::Int(Y_SIZE)),
]);
static MAX_DISTANCE: Schema = Schema::Either(&FULL_DISTANCE, &codec_int_range(1, MAX_HORIZONTAL));

static PADDING_RECORD: Schema = Schema::Record(&[lenient("bottom", &NON_NEGATIVE_INT, Preset::Int(0)), lenient("top", &NON_NEGATIVE_INT, Preset::Int(0))]);
static PADDING: Schema = Schema::Either(&NON_NEGATIVE_INT, &PADDING_RECORD);
const NO_PADDING: Preset = Preset::Built(|| Value::First(Box::new(Value::Int(0))));

static JIGSAW_FIELDS: [Field; 11] = [
    inline(&SETTINGS),
    required("start_pool", &TEMPLATE_POOL),
    optional("start_jigsaw_name", &Schema::Identifier),
    required("size", &codec_int_range(0, 20)),
    required("start_height", &HEIGHT_PROVIDER),
    required("use_expansion_hack", &Schema::Bool),
    optional("project_start_to_heightmap", &HEIGHTMAP),
    required("max_distance_from_center", &MAX_DISTANCE),
    defaulted("pool_aliases", &list(&POOL_ALIAS), Preset::EmptyList),
    defaulted("dimension_padding", &PADDING, NO_PADDING),
    defaulted("liquid_settings", &LIQUID_SETTINGS, Preset::Str("apply_waterlogging")),
];

pub fn max_horizontal(distance: &Value) -> i32 {
    match distance {
        Value::First(full) => full.at(0).int(),
        Value::Second(both) => both.int(),
        other => panic!("a max distance is a record or a number, not {other:?}"),
    }
}

fn verify_range(value: &Value) -> Option<String> {
    let edge = if value.at(0).at(3).text() == "none" { 0 } else { TERRAIN_EDGE };
    (max_horizontal(value.at(7)) + edge > MAX_HORIZONTAL).then(|| "Horizontal structure size including terrain adaptation must not exceed 128".to_owned())
}

static SETUP: Schema = Schema::Record(&[
    required("placement", &Schema::Enum(&["on_land_surface", "partly_buried", "on_ocean_floor", "in_mountain", "underground", "in_nether"])),
    required("air_pocket_probability", &UNIT_FLOAT),
    required("mossiness", &UNIT_FLOAT),
    required("overgrown", &Schema::Bool),
    required("vines", &Schema::Bool),
    required("can_be_cold", &Schema::Bool),
    required("replace_with_blackstone", &Schema::Bool),
    required("weight", &POSITIVE_FLOAT),
]);

static GLOWSTONE_SETUP: Schema = Schema::Record(&[
    required("placement", &Schema::Enum(&["on_land_surface", "partly_buried", "on_ocean_floor"])),
    required("air_pocket_probability", &UNIT_FLOAT),
    required("mossiness", &UNIT_FLOAT),
    required("overgrown", &Schema::Bool),
    required("vines", &Schema::Bool),
    required("replace_with_holystone", &Schema::Bool),
    required("weight", &POSITIVE_FLOAT),
]);

pub static STRUCTURE_DIRECT: Schema = Schema::Dispatch(Dispatch {
    key: "type",
    kinds: Kinds::Registry("minecraft:worldgen/structure_type"),
    cases: &[
        case("minecraft:buried_treasure", &SIMPLE),
        case("minecraft:desert_pyramid", &SIMPLE),
        case("minecraft:end_city", &SIMPLE),
        case("minecraft:fortress", &SIMPLE),
        case("minecraft:igloo", &SIMPLE),
        case("minecraft:jigsaw", &Schema::Custom(&Checked { fields: &JIGSAW_FIELDS, check: verify_range })),
        case("minecraft:jungle_temple", &SIMPLE),
        case("minecraft:mineshaft", &Schema::Record(&[inline(&SETTINGS), required("mineshaft_type", &Schema::Enum(&["normal", "mesa"]))])),
        case("minecraft:nether_fossil", &Schema::Record(&[inline(&SETTINGS), required("height", &HEIGHT_PROVIDER)])),
        case("minecraft:ocean_monument", &SIMPLE),
        case(
            "minecraft:ocean_ruin",
            &Schema::Record(&[
                inline(&SETTINGS),
                required("biome_temp", &Schema::Enum(&["warm", "cold"])),
                required("large_probability", &UNIT_FLOAT),
                required("cluster_probability", &UNIT_FLOAT),
            ]),
        ),
        case("minecraft:ruined_portal", &Schema::Record(&[inline(&SETTINGS), required("setups", &non_empty_list(&SETUP))])),
        case("minecraft:shipwreck", &Schema::Record(&[inline(&SETTINGS), required("is_beached", &Schema::Bool)])),
        case("minecraft:stronghold", &SIMPLE),
        case("minecraft:swamp_hut", &SIMPLE),
        case("minecraft:woodland_mansion", &SIMPLE),
        // Friends & Foes' (`CitadelStructure` and its like), in builds that have them.
        case("friendsandfoes:citadel_structure", &MOD_JIGSAW),
        case("friendsandfoes:iceologer_cabin_structure", &MOD_JIGSAW),
        case("friendsandfoes:illusioner_shack_structure", &MOD_JIGSAW),
        case("friendsandfoes:illusioner_training_grounds_structure", &MOD_JIGSAW),
        // The Aether's (`com.aetherteam.aether.world.structure`).
        case(
            "aether:bronze_dungeon",
            &Schema::Record(&[
                inline(&SETTINGS),
                required("maxrooms", &INT),
                required("aboveBottom", &INT),
                required("belowTop", &INT),
                required(
                    "processor_settings",
                    &Schema::Record(&[
                        required("generic_room_processors", &PROCESSOR_LIST),
                        required("tunnel_processors", &PROCESSOR_LIST),
                        required("boss_room_processors", &PROCESSOR_LIST),
                    ]),
                ),
            ]),
        ),
        case(
            "aether:silver_dungeon",
            &Schema::Record(&[
                inline(&SETTINGS),
                required("maxY", &INT),
                required("belowTerrain", &INT),
                required("aboveTerrain", &INT),
                required("minY", &INT),
                required("rangeY", &INT),
                required(
                    "processor_settings",
                    &Schema::Record(&[
                        required("generic_room_processors", &PROCESSOR_LIST),
                        required("floor_processors", &PROCESSOR_LIST),
                        required("boss_room_processors", &PROCESSOR_LIST),
                    ]),
                ),
            ]),
        ),
        case(
            "aether:gold_dungeon",
            &Schema::Record(&[
                inline(&SETTINGS),
                required("stubcount", &INT),
                required("belowTerrain", &INT),
                required("minY", &INT),
                required("rangeY", &INT),
                required("islandFoliage", &PLACED_FEATURE),
                required("stubFoliage", &PLACED_FEATURE),
                required(
                    "processor_settings",
                    &Schema::Record(&[
                        required("island_processors", &PROCESSOR_LIST),
                        required("tunnel_processors", &PROCESSOR_LIST),
                        required("boss_room_processors", &PROCESSOR_LIST),
                    ]),
                ),
            ]),
        ),
        case(
            "aether:large_aercloud",
            &Schema::Record(&[inline(&SETTINGS), required("blocks", &BLOCK_STATE_PROVIDER), required("size", &INT), required("rangeY", &INT)]),
        ),
        case("aether:ruined_portal", &Schema::Record(&[inline(&SETTINGS), required("setups", &non_empty_list(&GLOWSTONE_SETUP))])),
        // Better End's (`org.betterx.betterend.world.structures.features`).
        case("betterend:end_bridge", &SIMPLE),
        case("betterend:end_lake", &SIMPLE),
        case("betterend:end_lake_normal", &SIMPLE),
        case("betterend:end_lake_rare", &SIMPLE),
        case("betterend:eternal_portal", &SIMPLE),
        case("betterend:giant_ice_star", &SIMPLE),
        case("betterend:giant_mossy_glowshroom", &SIMPLE),
        case("betterend:megalake", &SIMPLE),
        case("betterend:megalake_small", &SIMPLE),
        case("betterend:mountain", &SIMPLE),
        case("betterend:painted_mountain", &SIMPLE),
        case("betterend:small_island", &SIMPLE),
        case("betterend:sulphuric_cave", &SIMPLE),
    ],
});

/// Friends & Foes' jigsaw structures: vanilla's fields, a deeper size limit, and no settings for expansion, aliases,
/// padding or liquids, which it leaves at vanilla's defaults.
static MOD_JIGSAW: Schema = Schema::Record(&[
    inline(&SETTINGS),
    required("start_pool", &TEMPLATE_POOL),
    optional("start_jigsaw_name", &Schema::Identifier),
    required("size", &codec_int_range(0, 30)),
    required("start_height", &HEIGHT_PROVIDER),
    optional("project_start_to_heightmap", &HEIGHTMAP),
    required("max_distance_from_center", &MAX_DISTANCE),
]);
