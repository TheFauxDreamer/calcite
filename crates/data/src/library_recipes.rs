//! The recipes of BCLib's alloying furnace (End Stone Smelter) and anvils, and of Better End's infusion ritual.

use crate::recipes::{CraftedStack, Ingredient};

/// An ingredient as a mod's recipe sends it: its items, and the tag that lists them.
#[derive(Clone)]
pub struct NamedIngredient {
    pub tag: Option<Box<str>>,
    pub items: Ingredient,
}

impl NamedIngredient {
    pub fn test(&self, item: u32) -> bool {
        self.items.contains(&item)
    }
}

/// `AlloyingRecipe`.
pub struct AlloyingRecipe {
    pub recipe: u16,
    pub group: Box<str>,
    pub inputs: [NamedIngredient; 2],
    pub result: CraftedStack,
    pub experience: f32,
    pub time: i32,
}

impl AlloyingRecipe {
    pub fn matches(&self, [first, second]: [u32; 2]) -> bool {
        let [primary, secondary] = &self.inputs;
        primary.test(first) && secondary.test(second) || primary.test(second) && secondary.test(first)
    }
}

/// `AnvilRecipe`: a hammer on an item in an anvil.
pub struct AnvilRecipe {
    pub recipe: u16,
    pub input: NamedIngredient,
    pub input_count: i32,
    pub result: CraftedStack,
    pub allowed_tools: Option<Box<str>>,
    pub anvil_level: i32,
    pub damage: i32,
}

/// `InfusionRecipe`; the catalysts go clockwise from the north.
pub struct InfusionRecipe {
    pub recipe: u16,
    pub group: Box<str>,
    pub input: NamedIngredient,
    pub catalysts: [Option<NamedIngredient>; 8],
    pub result: CraftedStack,
    pub time: i32,
}

impl InfusionRecipe {
    /// Whether the item on the middle pedestal and those around it, `None` where there is none, are this recipe's.
    pub fn matches(&self, input: Option<u32>, catalysts: [Option<u32>; 8]) -> bool {
        input.is_some_and(|item| self.input.test(item))
            && self.catalysts.iter().zip(catalysts).all(|(wanted, item)| match (wanted, item) {
                (Some(wanted), Some(item)) => wanted.test(item),
                (wanted, item) => wanted.is_none() && item.is_none(),
            })
    }
}
