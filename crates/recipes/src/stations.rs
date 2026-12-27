use calcite_codec::json::{self, Members};
use calcite_codec::{DataResult, Either, Fields, json_nbt};
use calcite_data::{CookingKind, SmithingResult};
use calcite_items::{Value, decode_trim_pattern, encode_trim_pattern};
use calcite_java::json::JsonElement;
use calcite_loot::decode::holders::element;

use crate::display::{Display, Slot, station};
use crate::parts::{Source, ingredient_field, optional_ingredient, stack_field};
use crate::recipe::{COOKING_CATEGORIES, Decoded, Station, common, ungrouped};

const TRIM_PATTERNS: &str = "minecraft:trim_pattern";
const FOOD: usize = 0;
const BLOCKS: usize = 1;

fn cooking_kind(kind: &str) -> CookingKind {
    match kind {
        "minecraft:smelting" => CookingKind::Smelting,
        "minecraft:blasting" => CookingKind::Blasting,
        "minecraft:smoking" => CookingKind::Smoking,
        _ => CookingKind::Campfire,
    }
}

fn cooking_book(kind: CookingKind, category: usize) -> (&'static str, &'static str, &'static str) {
    match (kind, category) {
        (CookingKind::Smelting, FOOD) => ("minecraft:furnace_input", "minecraft:furnace", "minecraft:furnace_food"),
        (CookingKind::Smelting, BLOCKS) => ("minecraft:furnace_input", "minecraft:furnace", "minecraft:furnace_blocks"),
        (CookingKind::Smelting, _) => ("minecraft:furnace_input", "minecraft:furnace", "minecraft:furnace_misc"),
        (CookingKind::Blasting, BLOCKS) => ("minecraft:blast_furnace_input", "minecraft:blast_furnace", "minecraft:blast_furnace_blocks"),
        (CookingKind::Blasting, _) => ("minecraft:blast_furnace_input", "minecraft:blast_furnace", "minecraft:blast_furnace_misc"),
        (CookingKind::Smoking, _) => ("minecraft:smoker_input", "minecraft:smoker", "minecraft:smoker_food"),
        (CookingKind::Altar, _) => ("aether:altar_input", "aether:altar", "aether:enchanting_misc"),
        (CookingKind::Freezer, _) => ("aether:freezer_input", "aether:freezer", "aether:freezable_misc"),
        (CookingKind::Campfire, _) => ("minecraft:campfire_input", "minecraft:campfire", "minecraft:campfire"),
    }
}

pub fn cooking<'a>(kind: &str, members: &'a Members) -> DataResult<'a, Decoded> {
    let kind = cooking_kind(kind);
    let mut fields = Fields::new();
    let common = common(&mut fields, members, &COOKING_CATEGORIES);
    let input = ingredient_field(&mut fields, members, "ingredient");
    let result = stack_field(&mut fields, members, "result");
    let experience = fields.take(json::defaulted_field(members, "experience", || 0.0, json::float));
    let time = fields.take(json::field(members, "cookingtime", json::int));
    fields.finish(|| {
        let (common, input, result, experience, time) = (common?, input?, result?, experience?, time?);
        let (property, furnace, category) = cooking_book(kind, common.category);
        let display = Display::Furnace {
            ingredient: Slot::Tag(input.clone()),
            fuel: Slot::AnyFuel,
            result: Slot::Stack(result.clone()),
            station: station(furnace),
            duration: time,
            experience,
        };
        let mut decoded = Decoded::learnable(Station::Cooking { kind, input: input.items.clone(), result, time, experience }, common, category);
        decoded.displays.push(display);
        decoded.properties.push((property, input.clone()));
        decoded.requirements = vec![input];
        Some(decoded)
    })
}

pub fn stonecutting(members: &Members) -> DataResult<'_, Decoded> {
    let mut fields = Fields::new();
    let common = ungrouped(&mut fields, members);
    let input = ingredient_field(&mut fields, members, "ingredient");
    let result = stack_field(&mut fields, members, "result");
    fields.finish(|| {
        let (input, result) = (input?, result?);
        let display = Display::Stonecutter { input: Slot::Tag(input.clone()), result: Slot::Stack(result.clone()) };
        let mut decoded = Decoded::learnable(Station::Stonecutting { input: input.clone(), result }, common?, "minecraft:stonecutter");
        decoded.displays.push(display);
        decoded.requirements = vec![input];
        Some(decoded)
    })
}

fn trim_pattern(input: &JsonElement) -> DataResult<'_, Value> {
    match input {
        JsonElement::String(_) => element(TRIM_PATTERNS, input).map(Value::Reference),
        _ => json_nbt::decode_json(input, |tag| decode_trim_pattern(tag).detach()),
    }
}

fn tag(source: &Option<Source>) -> Slot {
    source.clone().map_or(Slot::Empty, Slot::Tag)
}

pub fn smithing<'a>(kind: &str, members: &'a Members) -> DataResult<'a, Decoded> {
    let trim = kind == "minecraft:smithing_trim";
    let mut fields = Fields::new();
    let common = ungrouped(&mut fields, members);
    let (template, base, addition) = if trim {
        let template = ingredient_field(&mut fields, members, "template").map(Some);
        let base = ingredient_field(&mut fields, members, "base");
        (template, base, ingredient_field(&mut fields, members, "addition").map(Some))
    } else {
        let template = optional_ingredient(&mut fields, members, "template");
        let base = ingredient_field(&mut fields, members, "base");
        (template, base, optional_ingredient(&mut fields, members, "addition"))
    };
    let result = if trim {
        fields.take(json::field(members, "pattern", trim_pattern)).map(Either::Right)
    } else {
        stack_field(&mut fields, members, "result").map(Either::Left)
    };
    fields.finish(|| {
        let (template, base, addition, result) = (template?, base?, addition?, result?);
        let (result, shown) = match result {
            Either::Left(stack) => (SmithingResult::Transform(stack.clone()), Slot::Stack(stack)),
            Either::Right(pattern) => (
                SmithingResult::Trim(encode_trim_pattern(&pattern)),
                Slot::SmithingTrim(Box::new(Slot::Tag(base.clone())), Box::new(tag(&addition)), pattern),
            ),
        };
        let display = Display::Smithing { template: tag(&template), base: Slot::Tag(base.clone()), addition: tag(&addition), result: shown };
        let station = Station::Smithing {
            template: template.as_ref().map(|source| source.items.clone()),
            base: base.items.clone(),
            addition: addition.as_ref().map(|source| source.items.clone()),
            result,
        };
        let mut decoded = Decoded::learnable(station, common?, "minecraft:smithing");
        decoded.displays.push(display);
        decoded.requirements = [template.clone(), Some(base.clone()), addition.clone()].into_iter().flatten().collect();
        decoded.properties.extend(addition.map(|addition| ("minecraft:smithing_addition", addition)));
        decoded.properties.push(("minecraft:smithing_base", base));
        decoded.properties.extend(template.map(|template| ("minecraft:smithing_template", template)));
        Some(decoded)
    })
}
