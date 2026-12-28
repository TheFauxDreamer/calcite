//! What Better End's world generation data holds (`org.betterx.betterend.world`), and World Weaver's types it uses
//! (`de.ambertation.wover`).

use super::block_predicates::{BLOCK_PREDICATE, MATCHING_BLOCK_TAG};
use super::block_states::BLOCK_STATE;
use super::features::{FEATURE, PLACED_FEATURE};
use super::height_providers::HEIGHT_PROVIDER;
use super::int_providers::INT_PROVIDER;
use super::placements::{CHANCE, PLACEMENT_MODIFIER};
use super::positions::{DIRECTION, VEC3I, ZERO};
use super::state_providers::BLOCK_STATE_PROVIDER;
use crate::schema::{FLOAT, INT, POSITIVE_INT, Preset, Schema, always, codec_int_range, defaulted, list, non_empty_list, optional, required};
use crate::value::Value;

const BLOCKS: Schema = Schema::HolderSet("minecraft:block");
const WORLD_Y: Schema = codec_int_range(-64, 320);

pub static RADIUS: Schema = Schema::Record(&[required("radius", &INT)]);
pub static SINGLE_PLANT: Schema = Schema::Record(&[
    required("state", &BLOCK_STATE_PROVIDER),
    required("radius", &INT),
    required("raw_heightmap", &Schema::Bool),
    required("chance", &INT),
]);
pub static DOUBLE_PLANT: Schema =
    Schema::Record(&[required("small_state", &BLOCK_STATE_PROVIDER), required("large_state", &BLOCK_STATE_PROVIDER), required("radius", &INT)]);
pub static VINE: Schema = Schema::Record(&[required("state", &BLOCK_STATE_PROVIDER), required("radius", &INT), required("max_length", &INT)]);
pub static WALL_PLANT: Schema = Schema::Record(&[required("state", &BLOCK_STATE_PROVIDER), required("radius", &INT)]);
pub static BUSH: Schema = Schema::Record(&[required("leaves", &BLOCK_STATE_PROVIDER), required("stem", &BLOCK_STATE_PROVIDER)]);
pub static BUSH_WITH_OUTER: Schema =
    Schema::Record(&[required("leaves", &BLOCK_STATE_PROVIDER), required("outer_leaves", &BLOCK_STATE_PROVIDER), required("stem", &BLOCK_STATE_PROVIDER)]);
pub static ARCH: Schema = Schema::Record(&[required("states", &BLOCK_STATE_PROVIDER), required("surface_function", &Schema::Enum(&["umbra_valley"]))]);
pub static THIN_ARCH: Schema = Schema::Record(&[required("states", &BLOCK_STATE_PROVIDER)]);
pub static ICE_STAR: Schema =
    Schema::Record(&[required("min_size", &FLOAT), required("max_size", &FLOAT), required("min_count", &INT), required("max_count", &INT)]);
pub static ORE_LAYER: Schema =
    Schema::Record(&[required("state", &BLOCK_STATE), required("radius", &FLOAT), required("min_y", &INT), required("max_y", &INT)]);
pub static SINGLE_BLOCK: Schema = Schema::Record(&[required("to_place", &BLOCK_STATE_PROVIDER)]);
pub static STALACTITE: Schema =
    Schema::Record(&[required("ceiling", &Schema::Bool), required("states", &BLOCK_STATE_PROVIDER), required("allowed_ground", &BLOCK_PREDICATE)]);
pub static SURFACE_COAT: Schema = Schema::Record(&[
    required("replaceable", &BLOCKS),
    required("protected", &BLOCKS),
    required("min_y", &WORLD_Y),
    required("max_y", &WORLD_Y),
    required("shell_depth", &codec_int_range(0, 16)),
]);
pub static STALACTITE_CLUSTER: Schema = Schema::Record(&[
    required("radius", &int_provider!(0, 16)),
    required("density", &float_provider!(0.0, 1.0)),
    required("pair_chance", &CHANCE),
    required("floor_feature", &FEATURE),
    required("ceil_feature", &FEATURE),
]);

/// World Weaver's `ConditionFeatureConfig`.
pub static CONDITION: Schema =
    Schema::Record(&[required("filter", &PLACEMENT_MODIFIER), required("filter_pass", &PLACED_FEATURE), optional("filter_fail", &PLACED_FEATURE)]);
/// World Weaver's `RandomPatchFeatureConfig`, as vanilla had it.
pub static RANDOM_PATCH: Schema = Schema::Record(&[
    always("tries", &POSITIVE_INT, Preset::Int(128)),
    always("xz_spread", &codec_int_range(0, 1024), Preset::Int(7)),
    always("y_spread", &codec_int_range(0, 256), Preset::Int(3)),
    required("feature", &PLACED_FEATURE),
]);

pub static EVERY_LAYER: Schema = Schema::Record(&[
    defaulted("min", &INT, Preset::Int(i32::MIN)),
    defaulted("max", &INT, Preset::Int(i32::MAX)),
    defaulted("top", &Schema::Bool, Preset::Bool(true)),
]);
pub static IS: Schema = Schema::Record(&[required("predicate", &BLOCK_PREDICATE), optional("offset", &VEC3I)]);
const DOWN: Preset = Preset::Built(|| Value::List(vec![Value::String("down".to_owned())]));
/// `BlockPredicates.ONLY_GROUND`.
const ONLY_GROUND: Preset = Preset::Built(|| {
    let fields = vec![Some(ZERO.value()), Some(Value::String("wunder:surfaces/terrain".to_owned()))];
    Value::Case(MATCHING_BLOCK_TAG, Box::new(Value::Record(fields)))
});
pub static SOLID_IN_DIR: Schema = Schema::Record(&[
    defaulted("dir", &non_empty_list(&DIRECTION), DOWN),
    defaulted("dist", &codec_int_range(1, 32), Preset::Int(12)),
    defaulted("random_select", &Schema::Bool, Preset::Bool(true)),
    defaulted("offset_in_dir", &INT, Preset::Int(0)),
    defaulted("surface_predicate", &BLOCK_PREDICATE, ONLY_GROUND),
]);

pub static IN_BIOME: Schema = Schema::Record(&[always("negate", &Schema::Bool, Preset::Bool(false)), required("biomes", &list(&Schema::Identifier))]);

pub static ROUND_CAVE: Schema =
    Schema::Record(&[required("probability", &CHANCE), required("y", &HEIGHT_PROVIDER), required("radius", &INT_PROVIDER), required("vertical_squash", &FLOAT)]);
pub static TUNNEL_CAVE: Schema = Schema::Record(&[required("probability", &CHANCE), required("threshold", &FLOAT)]);

const MAP_TYPES: Schema = Schema::Enum(&["vanilla", "square", "hex"]);
/// `WoverEndConfig`, with the defaults of its `DEFAULT`.
static END_CONFIG: Schema = Schema::Record(&[
    always("map_type", &MAP_TYPES, Preset::Str("hex")),
    always("generator_version", &Schema::Enum(&["vanilla", "paulevs"]), Preset::Str("vanilla")),
    always("with_void_biomes", &Schema::Bool, Preset::Bool(true)),
    always("inner_void_radius_squared", &INT, Preset::Int(1_048_576)),
    always("center_biomes_size", &INT, Preset::Int(256)),
    always("void_biomes_size", &INT, Preset::Int(256)),
    always("land_biomes_size", &INT, Preset::Int(256)),
    always("barrens_biomes_size", &INT, Preset::Int(256)),
    defaulted("cave_biomes_size", &INT, Preset::Int(128)),
    defaulted("cave_biomes_top_y", &INT, Preset::Int(48)),
    defaulted("cave_biomes_top_jitter", &INT, Preset::Int(8)),
]);
/// `WoverNetherConfig`, with the defaults of its `DEFAULT`.
static NETHER_CONFIG: Schema = Schema::Record(&[
    always("map_type", &MAP_TYPES, Preset::Str("hex")),
    always("biome_size", &INT, Preset::Int(256)),
    always("biome_size_vertical", &INT, Preset::Int(86)),
    always("use_vertical_biomes", &Schema::Bool, Preset::Bool(true)),
]);

fn defaults(config: &Schema) -> Value {
    let default = |field: &crate::schema::Field| match field.presence {
        crate::schema::Presence::Always(preset) | crate::schema::Presence::Default(preset) => Some(preset.value()),
        _ => None,
    };
    Value::Record(config.fields().iter().map(default).collect())
}

pub static END_BIOME_SOURCE: Schema =
    Schema::Record(&[required("seed", &Schema::Long), always("config", &END_CONFIG, Preset::Built(|| defaults(&END_CONFIG)))]);
pub static NETHER_BIOME_SOURCE: Schema =
    Schema::Record(&[required("seed", &Schema::Long), always("config", &NETHER_CONFIG, Preset::Built(|| defaults(&NETHER_CONFIG)))]);
