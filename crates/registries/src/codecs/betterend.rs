//! What Better End's world generation data holds (`org.betterx.betterend.world`), and World Weaver's types it uses
//! (`de.ambertation.wover`).

use super::attribute_values::SPAWNERS;
use super::block_predicates::{BLOCK_PREDICATE, MATCHING_BLOCK_TAG};
use super::block_states::BLOCK_STATE;
use super::climate::PARAMETER_POINT;
use super::features::{FEATURE, PLACED_FEATURE};
use super::float_providers::FLOAT_PROVIDER;
use super::height_providers::HEIGHT_PROVIDER;
use super::int_providers::INT_PROVIDER;
use super::materials::MATERIAL_RULE;
use super::placements::{CHANCE, PLACEMENT_MODIFIER};
use super::positions::{DIRECTION, VEC3I, ZERO};
use super::state_providers::BLOCK_STATE_PROVIDER;
use crate::schema::{
    DOUBLE, Dispatch, FLOAT, Field, INT, Kinds, POSITIVE_INT, Preset, Schema, always, by_name, case, codec_int_range, defaulted, inline, list, non_empty_list,
    optional, required,
};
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

const DEFAULT_PRIORITY: i32 = 1000;
pub const SURFACE_RULES: &str = "wover:wover/worldgen/surface_rules";
/// `AssignedSurfaceRuleImpl`: what covers the ground of one biome.
pub static SURFACE_RULE: Schema = Schema::Record(&[
    required("ruleSource", &MATERIAL_RULE),
    required("biome", &Schema::Identifier),
    always("priority", &INT, Preset::Int(DEFAULT_PRIORITY)),
]);

/// `NumericProvider`: picks one of a switch rule's rules.
pub static NUMERIC_PROVIDER: Schema = Schema::Dispatch(Dispatch {
    key: "type",
    kinds: Kinds::Registry("wover:wover/numeric_provider"),
    cases: &[
        case("wover:rnd_int", &Schema::Record(&[required("range", &INT)])),
        case("wover:nether_noise", &Schema::Record(&[required("nether_noise", &INT)])),
        case("betterend:sulphuric_surf", &Schema::Record(&[required("sulphuric_surf", &INT)])),
        case(
            "betterend:vertical_band",
            &Schema::Record(&[
                required("noise", &Schema::Identifier),
                always("offset_scale", &DOUBLE, Preset::Double(4.0)),
                always("band_scale", &DOUBLE, Preset::Double(4.0)),
                always("xz_scale", &DOUBLE, Preset::Double(6.0)),
                always("y_scale", &DOUBLE, Preset::Double(1.3)),
            ]),
        ),
        case("betterend:split_noise", &Schema::Record(&[required("split_noise", &INT)])),
        case("betterend:umbra_srf", &Schema::Record(&[required("umbra_srf", &INT)])),
    ],
});
pub static SWITCH_RULE: Schema = Schema::Record(&[required("selector", &NUMERIC_PROVIDER), required("collection", &list(&MATERIAL_RULE))]);

/// `ConstantFloat.of(0.0F)`.
const SMOOTH: Preset = Preset::Built(|| Value::Case(0, Box::new(Value::Record(vec![Some(Value::Float(0.0))]))));
pub static THRESHOLD: Schema = Schema::Record(&[
    required("seed", &Schema::Long),
    always("threshold", &DOUBLE, Preset::Double(0.0)),
    always("roughness", &FLOAT_PROVIDER, SMOOTH),
    always("scale_x", &DOUBLE, Preset::Double(0.1)),
    always("scale_z", &DOUBLE, Preset::Double(0.1)),
]);
pub static VOLUME_THRESHOLD: Schema = Schema::Record(&[
    required("seed", &Schema::Long),
    always("threshold", &DOUBLE, Preset::Double(0.0)),
    always("roughness", &FLOAT_PROVIDER, SMOOTH),
    always("scale_x", &DOUBLE, Preset::Double(0.1)),
    always("scale_y", &DOUBLE, Preset::Double(0.1)),
    always("scale_z", &DOUBLE, Preset::Double(0.1)),
]);
pub static ROUGH_NOISE: Schema = Schema::Record(&[
    required("noise", &Schema::Identifier),
    required("min_threshold", &DOUBLE),
    always("max_threshold", &DOUBLE, Preset::Double(f64::MAX)),
    required("roughness", &FLOAT_PROVIDER),
]);

pub const BIOME_DATA: &str = "wover:wover/worldgen/biome_data";
static GENERATION_DATA: Schema =
    Schema::Record(&[defaulted("parameter_points", &list(&PARAMETER_POINT), Preset::EmptyList), optional("intended_placement", &Schema::Identifier)]);
const NO_GENERATION_DATA: Preset = Preset::Built(|| Value::Record(vec![Some(Value::List(Vec::new())), None]));
/// `BiomeData`.
static PLAIN_BIOME: Schema = Schema::Record(&PLAIN_FIELDS);
const PLAIN_FIELDS: [Field; 3] = [
    defaulted("fogDensity", &FLOAT, Preset::Float(1.0)),
    required("biome", &Schema::Identifier),
    defaulted("generation_data", &GENERATION_DATA, NO_GENERATION_DATA),
];
/// `WoverBiomeData`.
static WOVER_BIOME: Schema = Schema::Record(&[
    inline(&PLAIN_BIOME),
    defaulted("terrainHeight", &FLOAT, Preset::Float(0.1)),
    defaulted("genChance", &FLOAT, Preset::Float(1.0)),
    defaulted("edgeSize", &INT, Preset::Int(0)),
    defaulted("vertical", &Schema::Bool, Preset::Bool(false)),
    optional("edge", &Schema::Identifier),
    optional("parent", &Schema::Identifier),
]);
static SURFACE_MATERIAL: Schema =
    Schema::Record(&[required("top", &BLOCK_STATE), required("under", &BLOCK_STATE), required("alt", &BLOCK_STATE), required("floor_rule", &Schema::Bool)]);
/// `EndBiome`.
static END_BIOME: Schema =
    Schema::Record(&[inline(&WOVER_BIOME), always("has_caves", &Schema::Bool, Preset::Bool(true)), optional("surface", &SURFACE_MATERIAL)]);

/// What World Weaver knows of a biome beyond the biome itself.
pub static BIOME_DATA_ENTRY: Schema = Schema::Dispatch(Dispatch {
    key: "type",
    kinds: Kinds::Registry("wover:wover/biome_codec"),
    cases: &[
        case("wover:vanilla_data", &PLAIN_BIOME),
        case("wover:wover_data", &WOVER_BIOME),
        case("betterend:biome", &END_BIOME),
        case("betterend:cave_biome", &END_BIOME),
        case("betterend:empty_end_cave_biome", &END_BIOME),
        case("betterend:empty_smaragdant_cave_biome", &END_BIOME),
        case("betterend:lush_smaragdant_cave_biome", &END_BIOME),
        case("betterend:empty_aurora_cave_biome", &END_BIOME),
        case("betterend:lush_aurora_cave_biome", &END_BIOME),
        case("betterend:jade_cave_biome", &END_BIOME),
    ],
});

/// An entry of [`BIOME_DATA`], its layers taken apart.
pub struct BiomeData<'v> {
    plain: &'v Value,
    wover: Option<&'v Value>,
    end: Option<&'v Value>,
}

impl<'v> BiomeData<'v> {
    pub fn of(entry: &'v Value) -> BiomeData<'v> {
        let (index, body) = entry.case();
        match BIOME_DATA_ENTRY.case_name(index) {
            "wover:vanilla_data" => BiomeData { plain: body, wover: None, end: None },
            "wover:wover_data" => BiomeData { plain: body.at(0), wover: Some(body), end: None },
            _ => BiomeData { plain: body.at(0).at(0), wover: Some(body.at(0)), end: Some(body) },
        }
    }

    pub fn biome(&self) -> &'v str {
        self.plain.at(1).text()
    }

    pub fn intended_placement(&self) -> Option<&'v str> {
        self.plain.at(2).field(1).map(Value::text)
    }

    pub fn terrain_height(&self) -> Option<f32> {
        self.wover.map(|wover| wover.at(1).float())
    }

    pub fn gen_chance(&self) -> f32 {
        self.wover.map_or(1.0, |wover| wover.at(2).float())
    }

    pub fn edge_size(&self) -> i32 {
        self.wover.map_or(0, |wover| wover.at(3).int())
    }

    pub fn edge(&self) -> Option<&'v str> {
        self.wover.and_then(|wover| wover.field(5)).map(Value::text)
    }

    pub fn parent(&self) -> Option<&'v str> {
        self.wover.and_then(|wover| wover.field(6)).map(Value::text)
    }

    pub fn has_caves(&self) -> Option<bool> {
        self.end.map(|end| end.at(1).boolean())
    }

    /// Whether the entry is one of Better End's own (`EndBiome`), which all say what their ground is made of.
    pub fn is_end_biome(&self) -> bool {
        self.end.is_some()
    }

    /// The top, under and alternative top blocks (`SurfaceMaterialProvider`), none for plain end stone.
    pub fn surface(&self) -> Option<[&'v Value; 3]> {
        self.end.and_then(|end| end.field(2)).map(|surface| [surface.at(0), surface.at(1), surface.at(2)])
    }
}

/// World Weaver's changes to biomes (`BiomeModification`).
pub const BIOME_MODIFICATIONS: &str = "wover:wover/worldgen/biome_modifications";

static BIOME_PREDICATES: Schema = Schema::Record(&[required("predicates", &list(&BIOME_PREDICATE))]);
static NAMED_FEATURE: Schema = Schema::Record(&[required("feature_key", &Schema::Identifier)]);

pub static BIOME_PREDICATE: Schema = Schema::Dispatch(Dispatch {
    key: "type",
    kinds: Kinds::Registry("wover:wover/biome_predicates"),
    cases: &[
        case("wover:not", &Schema::Record(&[required("predicate", &BIOME_PREDICATE)])),
        case("wover:and", &BIOME_PREDICATES),
        case("wover:or", &BIOME_PREDICATES),
        case("wover:is_biome", &Schema::Record(&[required("biome_key", &Schema::Identifier)])),
        case("wover:has_tag", &Schema::Record(&[required("biome_tag", &Schema::Identifier)])),
        case("wover:in_dimension", &Schema::Record(&[required("dimension_key", &Schema::Identifier)])),
        case("wover:is_namespace", &Schema::Record(&[required("namespace", &Schema::String)])),
        case("wover:location_path_contains", &Schema::Record(&[required("needle", &Schema::String)])),
        case("wover:spawns", &Schema::Record(&[required("entity_type", &by_name("minecraft:entity_type"))])),
        case("wover:has_structure", &Schema::Record(&[required("structure_key", &Schema::Identifier)])),
        case("wover:has_placed_feature", &NAMED_FEATURE),
        case("wover:has_feature", &NAMED_FEATURE),
        case(
            "wover:config_is",
            &Schema::Record(&[
                required("config_file", &Schema::Identifier),
                required("path", &Schema::String),
                required("key", &Schema::String),
                required("value", &Schema::String),
            ]),
        ),
        case("wover:all", &Schema::Unit),
    ],
});

pub static BIOME_MODIFICATION: Schema = Schema::Record(&[
    required("predicate", &BIOME_PREDICATE),
    defaulted("features", &list(&list(&PLACED_FEATURE)), Preset::EmptyList),
    defaulted("feature_position", &Schema::Enum(&["append", "prepend"]), Preset::Str("append")),
    defaulted("biome_tags", &list(&Schema::Identifier), Preset::EmptyList),
    defaulted("spawns", &SPAWNERS, Preset::EmptyList),
]);

pub const REGISTRIES: [&str; 3] = [BIOME_DATA, SURFACE_RULES, BIOME_MODIFICATIONS];

pub fn present() -> bool {
    calcite_data::entry_id("minecraft:worldgen/biome_source", "wover:end_biome_source").is_some()
}
