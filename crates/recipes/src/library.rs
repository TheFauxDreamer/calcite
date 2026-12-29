//! BCLib's alloying and anvil recipes (`AlloyingRecipe`, `AnvilRecipe`) and Better End's `InfusionRecipe`. None has a
//! display, so a client's recipe book shows none of them; Fabric's recipe sync sends them instead.

use calcite_codec::json::{self, Members};
use calcite_codec::{DataResult, Fields};
use calcite_data::library_recipes::{AlloyingRecipe, AnvilRecipe, InfusionRecipe, NamedIngredient};
use calcite_data::{CraftedStack, RecipeData};
use calcite_java::json::JsonElement;
use calcite_loot::decode::holders::{identifier, item};
use calcite_protocol::{write_utf, write_varint};

use crate::display::holder_set;
use crate::parts::{Source, empty_patch, ingredient, ingredient_field, optional_ingredient, patch};
use crate::recipe::{Common, Decoded, Station};

pub const ALLOYING: &str = "bclib:alloying";
pub const ANVIL: &str = "bclib:smithing";
pub const INFUSION: &str = "betterend:infusion";
const ALLOYING_TIME: i32 = 350;
const CATALYSTS: [&str; 8] = ["north", "north_east", "east", "south_east", "south", "south_west", "west", "north_west"];
const MAX_STRING: usize = 32767;
/// `TagManagerImpl.NO_TAG`.
const NO_TAG: &str = "wunder:no_tag";

fn named(source: Source) -> NamedIngredient {
    NamedIngredient { tag: source.tag, items: source.items }
}

fn learnable(station: Station, group: String, category: &'static str, requirements: Vec<Source>) -> Decoded {
    let common = Common { show_notification: true, group, category: 0 };
    let mut decoded = Decoded::learnable(station, common, category);
    decoded.requirements = requirements;
    decoded
}

/// `ItemStackCodec.ItemAndCount`, and `InfusionRecipe`'s own result, which also has components.
fn result(input: &JsonElement, components: bool) -> DataResult<'_, CraftedStack> {
    json::map(input).flat_map(move |members| {
        let mut fields = Fields::new();
        let id = fields.take(json::field(members, "item", item));
        let count = fields.take(json::defaulted_field(members, "count", || 1, json::int));
        let patch = if components { fields.take(json::defaulted_field(members, "components", empty_patch, patch)) } else { Some(empty_patch()) };
        fields.finish(|| Some(CraftedStack { item: id?, count: count?, patch: patch? }))
    })
}

pub fn alloying(members: &Members) -> DataResult<'_, Decoded> {
    let mut fields = Fields::new();
    let inputs = fields.take(json::field(members, "ingredients", |list| json::list(list, ingredient)));
    let group = fields.take(json::lenient_field(members, "group", String::new, |input| json::string(input).map(str::to_owned)));
    let result = fields.take(json::field(members, "result", |stack| result(stack, false)));
    let experience = fields.take(json::defaulted_field(members, "experience", || 0.0, json::float));
    let time = fields.take(json::defaulted_field(members, "smelttime", || ALLOYING_TIME, json::int));
    // The mod reads fewer than two ingredients and then throws as soon as the recipe is looked at.
    if inputs.as_ref().is_some_and(|inputs| inputs.len() < 2) {
        return DataResult::fixed("An alloying recipe needs two ingredients");
    }
    fields.finish(|| {
        let mut inputs = inputs?.into_iter();
        let (primary, secondary) = (inputs.next()?, inputs.next()?);
        let group = group?;
        let recipe = AlloyingRecipe {
            recipe: 0,
            group: group.as_str().into(),
            inputs: [named(primary.clone()), named(secondary.clone())],
            result: result?,
            experience: experience?,
            time: time?,
        };
        Some(learnable(Station::Alloying(recipe), group, "bclib:alloying", vec![primary, secondary]))
    })
}

pub fn anvil(members: &Members) -> DataResult<'_, Decoded> {
    let mut fields = Fields::new();
    let input = ingredient_field(&mut fields, members, "input");
    let result = fields.take(json::field(members, "result", |stack| result(stack, false)));
    let input_count = fields.take(json::defaulted_field(members, "inputCount", || 1, json::int));
    let allowed_tools = fields.take(json::optional_field(members, "allowedTools", identifier));
    let anvil_level = fields.take(json::defaulted_field(members, "anvilLevel", || 1, json::int));
    let damage = fields.take(json::defaulted_field(members, "damage", || 1, json::int));
    fields.finish(|| {
        let input = input?;
        let recipe = AnvilRecipe {
            recipe: 0,
            input: named(input.clone()),
            input_count: input_count?,
            result: result?,
            allowed_tools: allowed_tools?.map(Into::into),
            anvil_level: anvil_level?,
            damage: damage?,
        };
        let mut decoded = learnable(Station::Anvil(recipe), String::new(), "bclib:anvil", vec![input]);
        decoded.special = true;
        Some(decoded)
    })
}

fn catalysts(input: &JsonElement) -> DataResult<'_, [Option<Source>; 8]> {
    json::map(input).flat_map(|members| {
        let mut fields = Fields::new();
        let found = CATALYSTS.map(|side| optional_ingredient(&mut fields, members, side));
        fields.finish(|| Some(found.map(Option::flatten)))
    })
}

pub fn infusion(members: &Members) -> DataResult<'_, Decoded> {
    let mut fields = Fields::new();
    let input = ingredient_field(&mut fields, members, "input");
    let result = fields.take(json::field(members, "result", |stack| result(stack, true)));
    let catalysts = fields.take(json::field(members, "catalysts", catalysts));
    let time = fields.take(json::defaulted_field(members, "time", || 1, json::int));
    let group = fields.take(json::defaulted_field(members, "group", String::new, |input| json::string(input).map(str::to_owned)));
    fields.finish(|| {
        let (input, catalysts, group) = (input?, catalysts?, group?);
        let requirements = std::iter::once(input.clone()).chain(catalysts.iter().flatten().cloned()).collect();
        let recipe = InfusionRecipe {
            recipe: 0,
            group: group.as_str().into(),
            input: named(input),
            catalysts: catalysts.map(|catalyst| catalyst.map(named)),
            result: result?,
            time: time?,
        };
        Some(learnable(Station::Infusion(recipe), group, "betterend:infusion", requirements))
    })
}

fn write_ingredient(out: &mut Vec<u8>, ingredient: &NamedIngredient) {
    holder_set(out, &Source { tag: ingredient.tag.clone(), items: ingredient.items.clone() });
}

fn write_text(out: &mut Vec<u8>, text: &str) {
    write_utf(out, text, MAX_STRING).expect("recipe texts fit a string");
}

fn write_result(out: &mut Vec<u8>, result: &CraftedStack) {
    write_varint(out, result.item as i32);
    write_varint(out, result.count);
}

/// The recipes of one of these serializers as Fabric's recipe sync sends them, or `None` for another serializer.
pub fn synced(data: &RecipeData, serializer: &str) -> Option<Vec<Vec<u8>>> {
    let start = |recipe: u16| {
        let mut out = Vec::new();
        write_text(&mut out, &data.recipe(recipe).name);
        out
    };
    let alloying = |recipe: &AlloyingRecipe| {
        let mut out = start(recipe.recipe);
        write_text(&mut out, &recipe.group);
        recipe.inputs.iter().for_each(|input| write_ingredient(&mut out, input));
        write_result(&mut out, &recipe.result);
        out.extend(recipe.experience.to_be_bytes());
        write_varint(&mut out, recipe.time);
        out
    };
    let anvil = |recipe: &AnvilRecipe| {
        let mut out = start(recipe.recipe);
        write_ingredient(&mut out, &recipe.input);
        write_result(&mut out, &recipe.result);
        write_varint(&mut out, recipe.input_count);
        write_text(&mut out, recipe.allowed_tools.as_deref().unwrap_or(NO_TAG));
        write_varint(&mut out, recipe.anvil_level);
        write_varint(&mut out, recipe.damage);
        out
    };
    let infusion = |recipe: &InfusionRecipe| {
        let mut out = start(recipe.recipe);
        write_ingredient(&mut out, &recipe.input);
        write_result(&mut out, &recipe.result);
        out.extend_from_slice(&recipe.result.patch);
        write_text(&mut out, &recipe.group);
        write_varint(&mut out, recipe.time);
        for catalyst in &recipe.catalysts {
            match catalyst {
                Some(catalyst) => write_ingredient(&mut out, catalyst),
                // An empty holder set.
                None => write_varint(&mut out, 1),
            }
        }
        out
    };
    let mods = &data.mods;
    Some(match serializer {
        ALLOYING => mods.alloying.iter().map(alloying).collect(),
        ANVIL => mods.anvil.iter().map(anvil).collect(),
        INFUSION => mods.infusion.iter().map(infusion).collect(),
        _ => return None,
    })
}
