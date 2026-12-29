use std::sync::Arc;

use calcite_data::library_recipes::{AlloyingRecipe, AnvilRecipe, InfusionRecipe};
use calcite_data::block_recipes::{BlockConversion, Incubation, PlacementBan};
use calcite_data::{
    BrewingRecipe, CookingRecipe, CraftingRule, RecipeData, RecipeDefinition, SmithingRecipe, StonecutterRecipe, entry_id,
};
use calcite_protocol::{write_utf, write_varint};

use crate::display::{self, Slot, holder_set};
use crate::parts::Source;
use crate::library::ALLOYING;
use crate::recipe::{Decoded, Station};

/// The Aether's property sets (`AetherRecipePropertySets`), which a build without it leaves out.
const MOD_PROPERTY_SETS: [&str; 3] = ["aether:altar_input", "aether:freezer_input", "aether:incubator_input"];

const PROPERTY_SETS: [&str; 9] = [
    "minecraft:smithing_base",
    "minecraft:smithing_template",
    "minecraft:smithing_addition",
    "minecraft:furnace_input",
    "minecraft:blast_furnace_input",
    "minecraft:smoker_input",
    "minecraft:campfire_input",
    "minecraft:brewing_input",
    "minecraft:brewing_reagent",
];

pub struct Finalized {
    pub data: RecipeData,
    pub warnings: Vec<String>,
}

#[derive(Default)]
struct Displays {
    groups: Vec<String>,
    bytes: Vec<u8>,
    offsets: Vec<u32>,
    ranges: Vec<(u32, u32)>,
}

impl Displays {
    fn group(&mut self, group: &str) -> i32 {
        if group.is_empty() {
            return 0;
        }
        let index = self.groups.iter().position(|known| known == group).unwrap_or_else(|| {
            self.groups.push(group.to_owned());
            self.groups.len() - 1
        });
        index as i32 + 1
    }

    fn add(&mut self, recipe: &Decoded, placeable: bool) -> std::ops::Range<u32> {
        let group = self.group(&recipe.group);
        let category = entry_id("minecraft:recipe_book_category", recipe.category).expect("recipe book categories are vanilla's") as i32;
        let first = self.ranges.len() as u32;
        for shown in &recipe.displays {
            write_varint(&mut self.bytes, self.ranges.len() as i32);
            let start = self.bytes.len() as u32;
            display::display(&mut self.bytes, shown);
            self.ranges.push((start, self.bytes.len() as u32));
            write_varint(&mut self.bytes, group);
            write_varint(&mut self.bytes, category);
            self.bytes.push(1);
            let requirements = if placeable { &recipe.requirements[..] } else { &[] };
            write_varint(&mut self.bytes, requirements.len() as i32);
            for requirement in requirements {
                holder_set(&mut self.bytes, requirement);
            }
            self.offsets.push(self.bytes.len() as u32);
        }
        first..self.ranges.len() as u32
    }
}

fn property_sets() -> impl Iterator<Item = &'static str> {
    let mods = entry_id("minecraft:recipe_type", "aether:enchanting").is_some();
    PROPERTY_SETS.into_iter().chain(MOD_PROPERTY_SETS.into_iter().filter(move |_| mods))
}

fn placeable(recipe: &Decoded) -> bool {
    recipe.special || (!recipe.requirements.is_empty() && recipe.requirements.iter().all(|source| !source.items.is_empty()))
}

fn property_set(recipes: &[(String, Decoded)], key: &str, unmapped: &[String]) -> Vec<u32> {
    let mut items: Vec<u32> = Vec::new();
    for (_, recipe) in recipes.iter().filter(|(name, recipe)| placeable(recipe) && !unmapped.contains(name)) {
        for (_, source) in recipe.properties.iter().filter(|(name, _)| *name == key) {
            for &item in source.items.iter() {
                if !items.contains(&item) {
                    items.push(item);
                }
            }
        }
    }
    items
}

fn update_recipes(sets: &[(&'static str, Vec<u32>)], cutting: &[(&Source, &StonecutterRecipe)]) -> Vec<u8> {
    let mut out = Vec::new();
    write_varint(&mut out, sets.len() as i32);
    for (key, items) in sets {
        write_utf(&mut out, key, 32767).expect("property set names fit a string");
        write_varint(&mut out, items.len() as i32);
        for &item in items {
            write_varint(&mut out, item as i32);
        }
    }
    write_varint(&mut out, cutting.len() as i32);
    for (input, recipe) in cutting {
        holder_set(&mut out, input);
        display::slot(&mut out, &Slot::Stack(recipe.result.clone()));
    }
    out
}

pub fn finalize(recipes: Vec<(String, Decoded)>) -> Finalized {
    finalize_unmapping(recipes, &[])
}

/// `finalize`, with recipes that stay registered but out of the recipe map (a mod's config leaving them out, as
/// Friends & Foes' `RecipeManagerMixin` does): their names resolve, but they get no displays, rules or property-set
/// items.
pub fn finalize_unmapping(recipes: Vec<(String, Decoded)>, unmapped: &[String]) -> Finalized {
    let mut data = RecipeData::default();
    let mut warnings = Vec::new();
    let mut displays = Displays { offsets: vec![0], ..Displays::default() };
    let sets: Vec<(&'static str, Vec<u32>)> = property_sets().map(|key| (key, property_set(&recipes, key, unmapped))).collect();
    let mut cutting_inputs = Vec::new();
    for (index, (name, recipe)) in recipes.into_iter().enumerate() {
        let id = index as u16;
        if unmapped.contains(&name) {
            let name: Arc<str> = Arc::from(name.as_str());
            data.by_name.insert(name.clone(), id);
            let empty = displays.ranges.len() as u32;
            data.recipes.push(RecipeDefinition { name, special: recipe.special, show_notification: recipe.show_notification, displays: empty..empty });
            data.rules.push(CraftingRule::None);
            data.unmapped.push(id);
            continue;
        }
        let name: Arc<str> = Arc::from(name.as_str());
        let placeable = placeable(&recipe);
        if !placeable {
            warnings.push(format!("Recipe {name} can't be placed due to empty ingredients and will be ignored"));
        }
        let range = displays.add(&recipe, placeable);
        data.by_name.insert(name.clone(), id);
        data.recipes.push(RecipeDefinition { name, special: recipe.special, show_notification: recipe.show_notification, displays: range });
        if let Station::Stonecutting { input, result } = &recipe.station
            && placeable
        {
            data.stonecutter.push(StonecutterRecipe { recipe: id, input: input.items.clone(), result: result.clone() });
            cutting_inputs.push(input.clone());
        }
        let rule = station_parts(&mut data, id, recipe.station);
        data.rules.push(rule);
    }
    let cutting: Vec<(&Source, &StonecutterRecipe)> = cutting_inputs.iter().zip(data.stonecutter.iter()).collect();
    data.update_recipes = update_recipes(&sets, &cutting);
    data.property_sets = sets
        .into_iter()
        .map(|(key, mut items)| {
            items.sort_unstable();
            (key, items.into_boxed_slice())
        })
        .collect();
    data.display_bytes = displays.bytes;
    data.display_offsets = displays.offsets;
    data.display_ranges = displays.ranges;
    if entry_id("minecraft:recipe_type", ALLOYING).is_some() {
        data.ranks = library_ranks(&data);
    }
    Finalized { data, warnings }
}

/// `RecipeManagerMixin.bcl_compare`: vanilla's recipes after every mod's, then by namespace and path.
fn library_ranks(data: &RecipeData) -> Vec<u16> {
    let split = |id: &u16| {
        let (namespace, path) = data.recipe(*id).name.split_once(':').expect("a recipe has a namespace");
        (namespace == "minecraft", namespace, path)
    };
    let mut order: Vec<u16> = (0..data.recipes.len() as u16).collect();
    order.sort_by(|first, second| split(first).cmp(&split(second)));
    let mut ranks = vec![0; order.len()];
    for (rank, id) in order.into_iter().enumerate() {
        ranks[usize::from(id)] = rank as u16;
    }
    ranks
}

fn station_parts(data: &mut RecipeData, recipe: u16, station: Station) -> CraftingRule {
    match station {
        Station::Crafting(rule) => return rule,
        Station::Cooking { kind, input, result, time, experience } => data.cooking.push(CookingRecipe { recipe, kind, input, result, time, experience }),
        Station::Smithing { template, base, addition, result } => data.smithing.push(SmithingRecipe { recipe, template, base, addition, result }),
        Station::Brewing { input, input_test, reagent, reagent_test, result } => {
            data.brewing.push(BrewingRecipe { recipe, input, input_test, reagent, reagent_test, result })
        }
        Station::Conversion(conversion) => data.mods.conversions.push(BlockConversion { recipe, ..conversion }),
        Station::Ban(ban) => data.mods.bans.push(PlacementBan { recipe, ..ban }),
        Station::Incubation(incubation) => data.mods.incubations.push(Incubation { recipe, ..incubation }),
        Station::Alloying(alloying) => data.mods.alloying.push(AlloyingRecipe { recipe, ..alloying }),
        Station::Anvil(anvil) => data.mods.anvil.push(AnvilRecipe { recipe, ..anvil }),
        Station::Infusion(infusion) => data.mods.infusion.push(InfusionRecipe { recipe, ..infusion }),
        Station::Stonecutting { .. } => {}
    }
    CraftingRule::None
}
