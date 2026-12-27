use super::int_providers::INT_PROVIDER;
use super::placements::CHANCE;
use super::positions::DIRECTION;
use super::state_providers::BLOCK_STATE_PROVIDER;
use crate::schema::{Dispatch, Field, Kinds, NON_NEGATIVE_INT, POSITIVE_INT, Preset, Schema, case, codec_int_range, defaulted, non_empty_list, optional, required};

const BLOCKS: Schema = Schema::HolderSet("minecraft:block");
const FOLIAGE: [Field; 2] = [required("radius", &int_provider!(0, 16)), required("offset", &int_provider!(0, 16))];
static FOLIAGE_ONLY: [Field; 2] = FOLIAGE;
static BLOB: [Field; 3] = [FOLIAGE[0], FOLIAGE[1], required("height", &codec_int_range(0, 16))];
static SPRUCE: [Field; 3] = [FOLIAGE[0], FOLIAGE[1], required("trunk_height", &int_provider!(0, 24))];
static PINE: [Field; 3] = [FOLIAGE[0], FOLIAGE[1], required("height", &int_provider!(0, 24))];
static MEGA_PINE: [Field; 3] = [FOLIAGE[0], FOLIAGE[1], required("crown_height", &int_provider!(0, 24))];

pub static FOLIAGE_PLACER: Schema = Schema::Dispatch(Dispatch {
    key: "type",
    kinds: Kinds::Registry("minecraft:worldgen/foliage_placer_type"),
    cases: &[
        case("minecraft:blob_foliage_placer", &Schema::Record(&BLOB)),
        case("minecraft:spruce_foliage_placer", &Schema::Record(&SPRUCE)),
        case("minecraft:pine_foliage_placer", &Schema::Record(&PINE)),
        case("minecraft:acacia_foliage_placer", &Schema::Record(&FOLIAGE_ONLY)),
        case("minecraft:bush_foliage_placer", &Schema::Record(&BLOB)),
        case("minecraft:fancy_foliage_placer", &Schema::Record(&BLOB)),
        case("minecraft:jungle_foliage_placer", &Schema::Record(&BLOB)),
        case("minecraft:mega_pine_foliage_placer", &Schema::Record(&MEGA_PINE)),
        case("minecraft:dark_oak_foliage_placer", &Schema::Record(&FOLIAGE_ONLY)),
        case(
            "minecraft:random_spread_foliage_placer",
            &Schema::Record(&[FOLIAGE[0], FOLIAGE[1], required("foliage_height", &int_provider!(1, 512)), required("leaf_placement_attempts", &codec_int_range(0, 256))]),
        ),
        case(
            "minecraft:cherry_foliage_placer",
            &Schema::Record(&[
                FOLIAGE[0],
                FOLIAGE[1],
                required("height", &int_provider!(4, 16)),
                required("wide_bottom_layer_hole_chance", &CHANCE),
                required("corner_hole_chance", &CHANCE),
                required("hanging_leaves_chance", &CHANCE),
                required("hanging_leaves_extension_chance", &CHANCE),
            ]),
        ),
        case(
            "minecraft:poplar_foliage_placer",
            &Schema::Record(&[FOLIAGE[0], FOLIAGE[1], required("height", &int_provider!(5, 16)), required("side_hole_chance", &CHANCE)]),
        ),
        case("aether:crystal_foliage_placer", &Schema::Record(&SPRUCE)),
        case("aether:golden_oak_foliage_placer", &Schema::Record(&SPRUCE)),
        case("aether:holiday_foliage_placer", &Schema::Record(&SPRUCE)),
    ],
});

static ABOVE_ROOT: Schema = Schema::Record(&[required("above_root_provider", &BLOCK_STATE_PROVIDER), required("above_root_placement_chance", &CHANCE)]);
static MANGROVE: Schema = Schema::Record(&[
    required("can_grow_through", &BLOCKS),
    required("muddy_roots_in", &BLOCKS),
    required("muddy_roots_provider", &BLOCK_STATE_PROVIDER),
    required("max_root_width", &codec_int_range(1, 12)),
    required("max_root_length", &codec_int_range(1, 64)),
    required("random_skew_chance", &CHANCE),
]);

pub static ROOT_PLACER: Schema = Schema::Dispatch(Dispatch {
    key: "type",
    kinds: Kinds::Registry("minecraft:worldgen/root_placer_type"),
    cases: &[case(
        "minecraft:mangrove_root_placer",
        &Schema::Record(&[
            required("trunk_offset_y", &INT_PROVIDER),
            required("root_provider", &BLOCK_STATE_PROVIDER),
            optional("above_root_placement", &ABOVE_ROOT),
            required("mangrove_root_placement", &MANGROVE),
        ]),
    )],
});

pub static FEATURE_SIZE: Schema = Schema::Dispatch(Dispatch {
    key: "type",
    kinds: Kinds::Registry("minecraft:worldgen/feature_size_type"),
    cases: &[
        case(
            "minecraft:two_layers_feature_size",
            &Schema::Record(&[
                defaulted("limit", &codec_int_range(0, 81), Preset::Int(1)),
                defaulted("lower_size", &codec_int_range(0, 16), Preset::Int(0)),
                defaulted("upper_size", &codec_int_range(0, 16), Preset::Int(1)),
                optional("min_clipped_height", &codec_int_range(0, 80)),
            ]),
        ),
        case(
            "minecraft:three_layers_feature_size",
            &Schema::Record(&[
                defaulted("limit", &codec_int_range(0, 80), Preset::Int(1)),
                defaulted("upper_limit", &codec_int_range(0, 80), Preset::Int(1)),
                defaulted("lower_size", &codec_int_range(0, 16), Preset::Int(0)),
                defaulted("middle_size", &codec_int_range(0, 16), Preset::Int(1)),
                defaulted("upper_size", &codec_int_range(0, 16), Preset::Int(1)),
                optional("min_clipped_height", &codec_int_range(0, 80)),
            ]),
        ),
    ],
});

static PROBABILITY: Schema = Schema::Record(&[required("probability", &CHANCE)]);
static DIRECTIONS: Schema = non_empty_list(&DIRECTION);

pub static TREE_DECORATOR: Schema = Schema::Dispatch(Dispatch {
    key: "type",
    kinds: Kinds::Registry("minecraft:worldgen/tree_decorator_type"),
    cases: &[
        case("minecraft:trunk_vine", &Schema::Unit),
        case("minecraft:leave_vine", &PROBABILITY),
        case(
            "minecraft:pale_moss",
            &Schema::Record(&[required("leaves_probability", &CHANCE), required("trunk_probability", &CHANCE), required("ground_probability", &CHANCE)]),
        ),
        case("minecraft:creaking_heart", &PROBABILITY),
        case("minecraft:cocoa", &PROBABILITY),
        case("minecraft:shelf_mushroom", &PROBABILITY),
        case("minecraft:beehive", &PROBABILITY),
        case("minecraft:alter_ground", &Schema::Record(&[required("provider", &BLOCK_STATE_PROVIDER)])),
        case(
            "minecraft:attached_to_leaves",
            &Schema::Record(&[
                required("probability", &CHANCE),
                required("exclusion_radius_xz", &codec_int_range(0, 16)),
                required("exclusion_radius_y", &codec_int_range(0, 16)),
                required("block_provider", &BLOCK_STATE_PROVIDER),
                required("required_empty_blocks", &codec_int_range(1, 16)),
                required("directions", &DIRECTIONS),
            ]),
        ),
        case(
            "minecraft:place_on_ground",
            &Schema::Record(&[
                defaulted("tries", &POSITIVE_INT, Preset::Int(128)),
                defaulted("radius", &NON_NEGATIVE_INT, Preset::Int(2)),
                defaulted("height", &NON_NEGATIVE_INT, Preset::Int(1)),
                required("block_state_provider", &BLOCK_STATE_PROVIDER),
            ]),
        ),
        case(
            "minecraft:attached_to_logs",
            &Schema::Record(&[required("probability", &CHANCE), required("block_provider", &BLOCK_STATE_PROVIDER), required("directions", &DIRECTIONS)]),
        ),
        case("aether:holiday_tree_decorator", &Schema::Record(&[required("provider", &BLOCK_STATE_PROVIDER)])),
    ],
});
