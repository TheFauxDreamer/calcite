//! The Aether's stations: the Altar and the Freezer (`AetherCookingSerializer`, `AltarRepairRecipe`) and the
//! Incubator (`IncubationRecipe`).

use calcite_codec::json::{self, Members};
use calcite_codec::{DataResult, Fields, json_nbt};
use calcite_data::block_recipes::{FuelRecipe, FuelStation, Incubation, burn_times};
use calcite_data::{CraftedStack, entry_id};
use calcite_loot::decode::holders::by_name;
use calcite_nbt::Tag;

use crate::display::{Display, Slot, station};
use crate::parts::{Source, enumerated, ingredient_field, stack_field};
use crate::recipe::{Common, Decoded, Station, show_notification};

const CATEGORIES: [&str; 7] = ["enchanting_food", "enchanting_blocks", "enchanting_misc", "enchanting_repair", "freezable_blocks", "freezable_misc", "unknown"];
const BOOK: [&str; 7] = [
    "aether:enchanting_food",
    "aether:enchanting_blocks",
    "aether:enchanting_misc",
    "aether:enchanting_repair",
    "aether:freezable_blocks",
    "aether:freezable_misc",
    "aether:enchanting_misc",
];
const REPAIR: usize = 3;
const ENCHANTING_TIME: i32 = 250;
const FREEZING_TIME: i32 = 800;
const REPAIR_TIME: i32 = 500;
const INCUBATION_TIME: i32 = 500;

fn group<'a>(fields: &mut Fields<'a>, members: &'a Members) -> Option<String> {
    fields.take(json::defaulted_field(members, "group", String::new, |input| json::string(input).map(str::to_owned)))
}

/// `AbstractAetherCookingRecipe.fuelsOf`.
fn fuels(station: FuelStation) -> Slot {
    let times = burn_times();
    let items = match station {
        FuelStation::Altar => &times.altar,
        FuelStation::Freezer => &times.freezer,
    };
    if items.is_empty() { Slot::Empty } else { Slot::Composite(items.iter().map(|(item, _)| Slot::Item(*item)).collect()) }
}

pub fn fuelled<'a>(kind: &str, members: &'a Members) -> DataResult<'a, Decoded> {
    let repair = kind == "aether:repairing";
    let (at, default_time) = if kind == "aether:freezing" { (FuelStation::Freezer, FREEZING_TIME) } else { (FuelStation::Altar, ENCHANTING_TIME) };
    let mut fields = Fields::new();
    let show_notification = show_notification(&mut fields, members);
    let group = group(&mut fields, members);
    let (category, input, result, experience, time) = if repair {
        let input = ingredient_field(&mut fields, members, "ingredient");
        let time = fields.take(json::defaulted_field(members, "repairTime", || REPAIR_TIME, json::int));
        let result = input.as_ref().map(|input| CraftedStack { item: input.items.first().copied().unwrap_or(0), count: 1, patch: crate::parts::empty_patch() });
        (Some(REPAIR), input, result, Some(0.0), time)
    } else {
        let category = fields.take(json::field(members, "category", |input| enumerated(input, &CATEGORIES)));
        let input = ingredient_field(&mut fields, members, "ingredient");
        let result = stack_field(&mut fields, members, "result");
        let experience = fields.take(json::defaulted_field(members, "experience", || 0.0, json::float));
        let time = fields.take(json::defaulted_field(members, "cookingtime", move || default_time, json::int));
        (category, input, result, experience, time)
    };
    fields.finish(|| {
        let (input, result, experience, time) = (input?, result?, experience?, time?);
        let category = category?;
        let (block, property) = match at {
            FuelStation::Altar => ("aether:altar", "aether:altar_input"),
            FuelStation::Freezer => ("aether:freezer", "aether:freezer_input"),
        };
        let display = Display::Furnace {
            ingredient: Slot::Tag(input.clone()),
            fuel: fuels(at),
            result: Slot::Stack(result.clone()),
            station: station(block),
            duration: time,
            experience,
        };
        let recipe = FuelRecipe { recipe: 0, station: at, repair, input: input.items.clone(), result, time, experience };
        let common = Common { show_notification: show_notification?, group: group?, category };
        let mut decoded = Decoded::learnable(Station::Fuelled(recipe), common, BOOK[category]);
        decoded.displays.push(display);
        decoded.properties.push((property, input.clone()));
        decoded.requirements = vec![input];
        Some(decoded)
    })
}

pub fn incubation(members: &Members) -> DataResult<'_, Decoded> {
    let mut fields = Fields::new();
    let group = group(&mut fields, members);
    let input: Option<Source> = ingredient_field(&mut fields, members, "ingredient");
    let entity = fields.take(json::field(members, "entity", |entity| by_name("minecraft:entity_type", entity)));
    let tag = fields.take(json::optional_field(members, "tag", |tag| {
        json_nbt::decode_json(tag, |tag| match tag {
            Tag::Compound(compound) => DataResult::Success(compound.clone()),
            other => {
                let shown = other.to_string();
                DataResult::error(move || format!("Not a compound tag: {shown}"))
            }
        }
        .detach())
    }));
    let time = fields.take(json::defaulted_field(members, "incubationtime", || INCUBATION_TIME, json::int));
    debug_assert!(entry_id("minecraft:recipe_book_category", "aether:incubation_misc").is_some());
    fields.finish(|| {
        let input = input?;
        let recipe = Incubation { recipe: 0, input: input.items.clone(), entity: entity?, tag: tag?, time: time? };
        let common = Common { show_notification: true, group: group?, category: 0 };
        let mut decoded = Decoded::learnable(Station::Incubation(recipe), common, "aether:incubation_misc");
        decoded.properties.push(("aether:incubator_input", input.clone()));
        decoded.requirements = vec![input];
        Some(decoded)
    })
}
