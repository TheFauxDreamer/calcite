use calcite_codec::DataResult;
use calcite_java::json::JsonElement;
use calcite_nbt::Tag;

use super::block_states::BLOCK_STATE;
use super::int_providers::POSITIVE_INT_PROVIDER;
use super::placements::{CHANCE, HEIGHTMAP};
use super::positions::DIRECTION;
use super::rule_tests::{POS_RULE_TEST, RULE_TEST};
use crate::decode::{Decoding, decode};
use crate::encode::encode;
use crate::schema::{Custom, Dispatch, FLOAT, INT, Kinds, Preset, Schema, by_name, case, defaulted, holder, lenient, list, optional, required};
use crate::text::dynamic;
use crate::value::Value;

pub const PROCESSOR_LIST_REGISTRY: &str = "minecraft:worldgen/processor_list";
const BLOCKS: Schema = Schema::HolderSet("minecraft:block");
const ALWAYS_TRUE: Preset = Preset::Built(|| Value::Case(0, Box::new(Value::Unit)));
const PASSTHROUGH: Preset = Preset::Built(|| Value::Case(1, Box::new(Value::Unit)));

pub struct CompoundNbt;

impl Custom for CompoundNbt {
    fn decode<'a>(&self, _: &Decoding, input: &'a JsonElement) -> DataResult<'a, Value> {
        match dynamic(input) {
            tag @ Tag::Compound(_) => DataResult::Success(Value::Nbt(tag)),
            other => DataResult::error(move || format!("Not a compound tag: {other}")),
        }
    }

    fn encode(&self, value: &Value) -> Tag {
        value.nbt().clone()
    }
}

static BLOCK_ENTITY_MODIFIER: Schema = Schema::Dispatch(Dispatch {
    key: "type",
    kinds: Kinds::Registry("minecraft:rule_block_entity_modifier"),
    cases: &[
        case("minecraft:clear", &Schema::Unit),
        case("minecraft:passthrough", &Schema::Unit),
        case("minecraft:append_static", &Schema::Record(&[required("data", &Schema::Custom(&CompoundNbt))])),
        case("minecraft:append_loot", &Schema::Record(&[required("loot_table", &Schema::Identifier)])),
    ],
});

static RULE: Schema = Schema::Record(&[
    required("input_predicate", &RULE_TEST),
    required("location_predicate", &RULE_TEST),
    lenient("position_predicate", &POS_RULE_TEST, ALWAYS_TRUE),
    required("output_state", &BLOCK_STATE),
    lenient("block_entity_modifier", &BLOCK_ENTITY_MODIFIER, PASSTHROUGH),
]);

pub static PROCESSOR: Schema = Schema::Dispatch(Dispatch {
    key: "processor_type",
    kinds: Kinds::Registry("minecraft:worldgen/structure_processor"),
    cases: &[
        case("minecraft:blackstone_replace", &Schema::Unit),
        case("minecraft:block_age", &Schema::Record(&[required("mossiness", &FLOAT)])),
        case("minecraft:block_ignore", &Schema::Record(&[required("blocks", &list(&BLOCK_STATE))])),
        case("minecraft:block_rot", &Schema::Record(&[optional("rottable_blocks", &BLOCKS), required("integrity", &CHANCE)])),
        case("minecraft:capped", &Schema::Record(&[required("delegate", &PROCESSOR), required("limit", &POSITIVE_INT_PROVIDER)])),
        case(
            "minecraft:gravity",
            &Schema::Record(&[defaulted("heightmap", &HEIGHTMAP, Preset::Str("WORLD_SURFACE_WG")), defaulted("offset", &INT, Preset::Int(0))]),
        ),
        case("minecraft:jigsaw_replacement", &Schema::Unit),
        case("minecraft:lava_submerged_block", &Schema::Unit),
        case("minecraft:nop", &Schema::Unit),
        case("minecraft:protected_blocks", &Schema::Record(&[required("value", &BLOCKS)])),
        case("minecraft:rule", &Schema::Record(&[required("rules", &list(&RULE))])),
        // Friends & Foes' and its Beekeeper Hut's (`template::processor::modded`), in builds that have them.
        case("beekeeperhut:beekeeper_hut_armor_stand_processor", &Schema::Unit),
        case("beekeeperhut:beekeeper_hut_item_frame_processor", &Schema::Unit),
        case(
            "friendsandfoes:citadel_bottom_processor",
            &Schema::Record(&[
                required("target_block", &BLOCK_STATE),
                required("target_block_output", &BLOCK_STATE),
                defaulted("direction", &DIRECTION, Preset::Str("down")),
                defaulted("pillar_length", &INT, Preset::Int(-1)),
            ]),
        ),
        case("friendsandfoes:iceologer_cabin_armor_stand_processor", &Schema::Unit),
        case("friendsandfoes:illusioner_shack_brewing_stand_processor", &Schema::Unit),
        case("friendsandfoes:illusioner_shack_item_frame_processor", &Schema::Unit),
        // The Aether's (`template::processor::aether`).
        case("aether:boss_room", &Schema::Unit),
        case("aether:double_drops", &Schema::Unit),
        case("aether:no_replace", &Schema::Record(&[required("baseblock", &by_name("minecraft:block"))])),
        case("aether:surface_rule", &Schema::Unit),
        case("aether:vertical_gradient", &Schema::Unit),
        case("aether:holystone_replace", &Schema::Unit),
        case("aether:glowstone_portal_age", &Schema::Record(&[required("mossiness", &FLOAT)])),
    ],
});

static PROCESSORS: Schema = list(&PROCESSOR);
static WRAPPED: Schema = Schema::Record(&[required("processors", &PROCESSORS)]);

pub struct ProcessorList;

pub static PROCESSOR_LIST_DIRECT: Schema = Schema::Custom(&ProcessorList);
pub static PROCESSOR_LIST: Schema = holder(PROCESSOR_LIST_REGISTRY, &PROCESSOR_LIST_DIRECT);

impl Custom for ProcessorList {
    fn decode<'a>(&self, decoding: &Decoding, input: &'a JsonElement) -> DataResult<'a, Value> {
        let wrapped = decode(decoding, &WRAPPED, input).map(|record| record.at(0).clone());
        calcite_codec::either(wrapped, || decode(decoding, &PROCESSORS, input)).map(calcite_codec::Either::unwrap)
    }

    fn encode(&self, value: &Value) -> Tag {
        encode(&WRAPPED, &Value::Record(vec![Some(value.clone())]))
    }
}
