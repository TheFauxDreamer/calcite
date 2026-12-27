//! `IGlobalLootModifier.DIRECT_CODEC`, for The Aether's modifiers.

use calcite_codec::json;
use calcite_codec::{DataResult, Fields, json_nbt};
use calcite_java::json::JsonElement;

use super::conditions::condition;
use super::holders::{dispatch, identifier, item, unported};
use super::references::References;
use crate::modifiers::{GlobalModifier, ModifierKind};

const MODIFIERS: &str = "neoforge:global_loot_modifier_serializers";

fn template(input: &JsonElement) -> DataResult<'_, (u32, calcite_items::Patch)> {
    json::map(input).flat_map(|members| {
        let mut fields = Fields::new();
        let id = fields.take(json::field(members, "id", item));
        let patch = fields.take(json::defaulted_field(members, "components", calcite_items::Patch::default, |components| {
            json_nbt::decode_json(components, |tag| calcite_items::decode_patch(&calcite_items::Stored, tag).detach())
        }));
        fields.finish(|| Some((id?, patch?)))
    })
}

pub fn global_modifier<'a>(input: &'a JsonElement, references: &References) -> DataResult<'a, GlobalModifier> {
    dispatch(MODIFIERS, input, |kind, members| {
        let mut fields = Fields::new();
        let conditions = fields.take(json::field(members, "conditions", |list| json::list(list, |term| condition(term, references))));
        let kind = match kind {
            "aether:remove_seeds" => Some(ModifierKind::RemoveSeeds),
            "aether:double_drops" => Some(ModifierKind::DoubleDrops),
            "aether:pig_drops" => Some(ModifierKind::PigDrops),
            "aether:enchanted_grass" => fields.take(json::field(members, "item", template)).map(|(item, _)| ModifierKind::EnchantedGrass(item)),
            "aether:gloves_loot" => {
                let gloves = fields.take(json::field(members, "gloves", template));
                let material = fields.take(json::field(members, "armor_material", identifier));
                (|| {
                    let (item, patch) = gloves?;
                    Some(ModifierKind::Gloves { item, patch, material: material?.into_boxed_str() })
                })()
            }
            other => fields.take(unported("global loot modifier", other)),
        };
        fields.finish(|| Some(GlobalModifier { conditions: conditions?, kind: kind? }))
    })
}
