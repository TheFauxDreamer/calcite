use calcite_codec::json::{self, Members};
use calcite_codec::Fields;
use calcite_data::block_recipes::{BlockConversion, Incubation, PlacementBan};
use calcite_data::library_recipes::{AlloyingRecipe, AnvilRecipe, InfusionRecipe};
use calcite_data::{CookingKind, CraftedStack, CraftingRule, Ingredient, SmithingResult, StackTest};

use crate::display::Display;
use crate::parts::{Source, enumerated};

pub enum Station {
    Crafting(CraftingRule),
    Cooking {
        kind: CookingKind,
        input: Ingredient,
        result: CraftedStack,
        time: i32,
        experience: f32,
    },
    Stonecutting {
        input: Source,
        result: CraftedStack,
    },
    Smithing {
        template: Option<Ingredient>,
        base: Ingredient,
        addition: Option<Ingredient>,
        result: SmithingResult,
    },
    Brewing {
        input: Ingredient,
        input_test: Option<StackTest>,
        reagent: Ingredient,
        reagent_test: Option<StackTest>,
        result: CraftedStack,
    },
    /// A mod's recipe; its `recipe` number is set once every recipe is known.
    Conversion(BlockConversion),
    Ban(PlacementBan),
    Incubation(Incubation),
    Alloying(AlloyingRecipe),
    Anvil(AnvilRecipe),
    Infusion(InfusionRecipe),
}

pub struct Decoded {
    pub station: Station,
    pub special: bool,
    pub show_notification: bool,
    pub group: String,
    pub category: &'static str,
    pub displays: Vec<Display>,
    pub requirements: Vec<Source>,
    pub properties: Vec<(&'static str, Source)>,
}

impl Decoded {
    pub fn special(station: Station) -> Decoded {
        Decoded {
            station,
            special: true,
            show_notification: false,
            group: String::new(),
            category: "minecraft:crafting_misc",
            displays: Vec::new(),
            requirements: Vec::new(),
            properties: Vec::new(),
        }
    }

    pub fn learnable(station: Station, common: Common, category: &'static str) -> Decoded {
        Decoded {
            station,
            special: false,
            show_notification: common.show_notification,
            group: common.group,
            category,
            displays: Vec::new(),
            requirements: Vec::new(),
            properties: Vec::new(),
        }
    }
}

pub struct Common {
    pub show_notification: bool,
    pub group: String,
    pub category: usize,
}

pub const CRAFTING_CATEGORIES: [&str; 4] = ["building", "redstone", "equipment", "misc"];
pub const COOKING_CATEGORIES: [&str; 3] = ["food", "blocks", "misc"];

pub fn show_notification<'a>(fields: &mut Fields<'a>, members: &'a Members) -> Option<bool> {
    fields.take(json::defaulted_field(members, "show_notification", || true, json::boolean))
}

pub fn common<'a>(fields: &mut Fields<'a>, members: &'a Members, categories: &'static [&'static str]) -> Option<Common> {
    let show_notification = show_notification(fields, members);
    let misc = categories.len() - 1;
    let category = fields.take(json::defaulted_field(members, "category", || misc, |input| enumerated(input, categories)));
    let group = fields.take(json::defaulted_field(members, "group", String::new, |input| json::string(input).map(str::to_owned)));
    Some(Common { show_notification: show_notification?, group: group?, category: category? })
}

pub fn ungrouped<'a>(fields: &mut Fields<'a>, members: &'a Members) -> Option<Common> {
    let show_notification = show_notification(fields, members)?;
    Some(Common { show_notification, group: String::new(), category: 0 })
}

pub fn crafting_category(category: usize) -> &'static str {
    [
        "minecraft:crafting_building_blocks",
        "minecraft:crafting_redstone",
        "minecraft:crafting_equipment",
        "minecraft:crafting_misc",
    ][category]
}
