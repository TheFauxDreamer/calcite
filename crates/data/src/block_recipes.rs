//! Recipes that turn one block into another or keep one from being placed, and recipes for stations of a mod's own:
//! The Aether's recipe types, on Nitrogen's `BlockStateIngredient` and `BlockPropertyPair`.

use crate::library_recipes::{AlloyingRecipe, AnvilRecipe, InfusionRecipe};
use crate::recipes::Ingredient;
use crate::{Block, BlockState};

/// `BlockPropertyPair`: a block, and the values its state must have. Names the block lacks were dropped on reading.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockPair {
    pub block: Block,
    pub properties: Option<Vec<(Box<str>, Box<str>)>>,
}

impl BlockPair {
    pub fn matches(&self, state: BlockState) -> bool {
        state.block() == self.block && self.properties.iter().flatten().all(|(name, value)| named_value(state, name) == Some(&**value))
    }

    /// `AbstractBlockStateRecipe.getResultState`: this block with what it shares with `original`, then its own values.
    pub fn result(&self, original: BlockState) -> BlockState {
        let state = self.block.with_properties_of(original);
        self.properties.iter().flatten().fold(state, |state, (name, value)| state.with_named(name, value).unwrap_or(state))
    }
}

fn named_value(state: BlockState, name: &str) -> Option<&'static str> {
    let property = state.block().property(name)?;
    state.value(property).map(|value| property.values()[value])
}

#[derive(Clone, Debug, PartialEq)]
pub enum BiomeKey {
    Biome(Box<str>),
    Tag(Box<str>),
}

impl BiomeKey {
    pub fn matches(&self, biome: u32) -> bool {
        const BIOMES: &str = "minecraft:worldgen/biome";
        match self {
            BiomeKey::Biome(name) => crate::entry_id(BIOMES, name) == Some(biome),
            BiomeKey::Tag(tag) => crate::tags().get(BIOMES, tag).is_some_and(|biomes| biomes.contains(&biome)),
        }
    }

    pub fn text(&self) -> String {
        match self {
            BiomeKey::Biome(name) => name.to_string(),
            BiomeKey::Tag(tag) => format!("#{tag}"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConversionKind {
    Ambrosium,
    SwetBall,
    Icestone,
    Accessory,
    Placement,
}

impl ConversionKind {
    /// The kind behind an id of the recipe type registry.
    pub fn of(recipe_type: u32) -> Option<ConversionKind> {
        Some(match crate::registry("minecraft:recipe_type")?.name_of(recipe_type as usize)? {
            "aether:ambrosium_enchanting" => ConversionKind::Ambrosium,
            "aether:swet_ball_conversion" => ConversionKind::SwetBall,
            "aether:icestone_freezable" => ConversionKind::Icestone,
            "aether:accessory_freezable" => ConversionKind::Accessory,
            "aether:placement_conversion" => ConversionKind::Placement,
            _ => return None,
        })
    }
}

pub struct BlockConversion {
    pub recipe: u16,
    pub kind: ConversionKind,
    pub ingredient: Vec<BlockPair>,
    pub result: BlockPair,
    pub biome: Option<BiomeKey>,
    pub function: Option<Box<str>>,
}

impl BlockConversion {
    /// `AbstractBlockStateRecipe.matches`, with `AbstractBiomeParameterRecipe`'s biome.
    pub fn matches(&self, state: BlockState, biome: impl FnOnce() -> Option<u32>) -> bool {
        self.ingredient.iter().any(|pair| pair.matches(state)) && self.biome.as_ref().is_none_or(|key| biome().is_some_and(|biome| key.matches(biome)))
    }
}

pub enum Banned {
    Items { tag: Option<Box<str>>, items: Ingredient },
    Blocks(Vec<BlockPair>),
}

pub struct PlacementBan {
    pub recipe: u16,
    pub biome: BiomeKey,
    pub bypass: Option<Vec<BlockPair>>,
    pub banned: Banned,
}

impl PlacementBan {
    /// `AbstractPlacementBanRecipe.matches`; `at` is the block the ban is checked against, which can let it through.
    fn holds(&self, at: BlockState, biome: Option<u32>) -> bool {
        !self.bypass.iter().flatten().any(|pair| pair.matches(at)) && biome.is_some_and(|biome| self.biome.matches(biome))
    }

    pub fn bans_item(&self, item: u32, at: BlockState, biome: Option<u32>) -> bool {
        matches!(&self.banned, Banned::Items { items, .. } if items.contains(&item)) && self.holds(at, biome)
    }

    pub fn bans_block(&self, state: BlockState, at: BlockState, biome: Option<u32>) -> bool {
        matches!(&self.banned, Banned::Blocks(blocks) if blocks.iter().any(|pair| pair.matches(state))) && self.holds(at, biome)
    }
}

pub struct Incubation {
    pub recipe: u16,
    pub input: Ingredient,
    pub entity: u32,
    pub tag: Option<calcite_nbt::Compound>,
    pub time: i32,
}

/// The mods' recipes, each list in the recipe map's order.
#[derive(Default)]
pub struct ModRecipes {
    pub conversions: Vec<BlockConversion>,
    pub bans: Vec<PlacementBan>,
    pub incubations: Vec<Incubation>,
    pub alloying: Vec<AlloyingRecipe>,
    pub anvil: Vec<AnvilRecipe>,
    pub infusion: Vec<InfusionRecipe>,
}

/// NeoForge's data maps as Nitrogen loads them: how long an item burns in a mod's station.
#[derive(Default)]
pub struct BurnTimes {
    pub altar: Vec<(u32, i32)>,
    pub freezer: Vec<(u32, i32)>,
    pub incubator: Vec<(u32, i32)>,
}

static BURN_TIMES: std::sync::RwLock<Option<std::sync::Arc<BurnTimes>>> = std::sync::RwLock::new(None);

pub fn burn_times() -> std::sync::Arc<BurnTimes> {
    BURN_TIMES.read().expect("the burn time lock is never poisoned").clone().unwrap_or_default()
}

impl BurnTimes {
    fn of(times: &[(u32, i32)], item: u32) -> Option<i32> {
        times.iter().find(|(fuel, _)| *fuel == item).map(|(_, time)| *time)
    }

    pub fn altar(&self, item: u32) -> Option<i32> {
        BurnTimes::of(&self.altar, item)
    }

    pub fn freezer(&self, item: u32) -> Option<i32> {
        BurnTimes::of(&self.freezer, item)
    }

    pub fn incubator(&self, item: u32) -> Option<i32> {
        BurnTimes::of(&self.incubator, item)
    }
}

pub fn install_burn_times(times: BurnTimes) {
    *BURN_TIMES.write().expect("the burn time lock is never poisoned") = Some(std::sync::Arc::new(times));
}
