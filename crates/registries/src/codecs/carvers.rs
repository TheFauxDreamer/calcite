use super::betterend;
use super::float_providers::{FLOAT_PROVIDER, FloatProvider, NON_NEGATIVE_FLOAT_PROVIDER};
use super::height_providers::HEIGHT_PROVIDER;
use super::int_providers::NON_NEGATIVE_INT_PROVIDER;
use crate::schema::{Dispatch, FLOAT, Kinds, POSITIVE_INT, Preset, Schema, case, codec_float_range, defaulted, required};
use crate::value::Value;

const PROBABILITY: Schema = codec_float_range(0.0, 1.0);
const FLOOR_LEVEL: Schema = Schema::Custom(&FloatProvider::within(-1.0, 1.0));
const ONE: Preset = Preset::Built(|| Value::Case(0, Box::new(Value::Record(vec![Some(Value::Float(1.0))]))));

static SHAPE: Schema = Schema::Record(&[
    required("distance_factor", &FLOAT_PROVIDER),
    required("thickness", &FLOAT_PROVIDER),
    required("width_smoothness", &POSITIVE_INT),
    required("horizontal_radius_factor", &FLOAT_PROVIDER),
    required("vertical_radius_default_factor", &FLOAT),
    required("vertical_radius_center_factor", &FLOAT),
    required("y_scale", &FLOAT_PROVIDER),
]);

pub static CARVER_DIRECT: Schema = Schema::Dispatch(Dispatch {
    key: "type",
    kinds: Kinds::Registry("minecraft:worldgen/carver_type"),
    cases: &[
        case(
            "minecraft:cave",
            &Schema::Record(&[
                required("probability", &PROBABILITY),
                required("y", &HEIGHT_PROVIDER),
                required("count", &NON_NEGATIVE_INT_PROVIDER),
                required("thickness", &NON_NEGATIVE_FLOAT_PROVIDER),
                defaulted("weird_thickness_bias", &Schema::Bool, Preset::Bool(false)),
                required("room_vertical_radius_multiplier", &FLOAT_PROVIDER),
                required("horizontal_radius_multiplier", &FLOAT_PROVIDER),
                required("vertical_radius_multiplier", &FLOAT_PROVIDER),
                defaulted("start_vertical_radius_multiplier", &FLOAT_PROVIDER, ONE),
                required("floor_level", &FLOOR_LEVEL),
            ]),
        ),
        case(
            "minecraft:canyon",
            &Schema::Record(&[
                required("probability", &PROBABILITY),
                required("y", &HEIGHT_PROVIDER),
                required("vertical_rotation", &FLOAT_PROVIDER),
                required("shape", &SHAPE),
            ]),
        ),
        case("betterend:end_round_cave", &betterend::ROUND_CAVE),
        case("betterend:end_tunnel_cave", &betterend::TUNNEL_CAVE),
    ],
});
