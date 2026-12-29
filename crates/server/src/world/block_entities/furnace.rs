use calcite_data::identifier;
use calcite_items::{ItemStack, Value};
use calcite_nbt::{Compound, Tag};

use super::components::{Collected, ItemView};
use super::container::{apply_base, collect_base, load_items, save_items};
use super::{custom_name, int_or, lock};
use crate::game::component::{self, Component};

const SIZE: usize = 3;
const DEFAULT_SPEED_MULTIPLIER: f32 = 1.0;

#[derive(Clone, Debug)]
pub struct Furnace {
    pub name: Option<Box<Component>>,
    pub items: Vec<Option<ItemStack>>,
    pub lock: Option<Value>,
    pub cooking_timer: i32,
    pub cooking_total_time: i32,
    pub lit_time_remaining: i32,
    pub lit_total_time: i32,
    pub speed_multiplier: f32,
    pub recipes_used: Vec<(String, i32)>,
    pub last_recipe: Option<std::sync::Arc<str>>,
    /// The Aether's machines: what an ingredient left behind (`remainderItem`), which hoppers may take.
    pub remainder: Option<u32>,
}

impl PartialEq for Furnace {
    fn eq(&self, other: &Furnace) -> bool {
        self.name == other.name
            && self.items == other.items
            && self.cooking_timer == other.cooking_timer
            && self.cooking_total_time == other.cooking_total_time
            && self.lit_time_remaining == other.lit_time_remaining
            && self.lit_total_time == other.lit_total_time
            && self.speed_multiplier.to_bits() == other.speed_multiplier.to_bits()
            && self.recipes_used == other.recipes_used
    }
}

impl Default for Furnace {
    fn default() -> Furnace {
        Furnace {
            name: None,
            lock: None,
            items: vec![None; SIZE],
            cooking_timer: 0,
            cooking_total_time: 0,
            lit_time_remaining: 0,
            lit_total_time: 0,
            speed_multiplier: DEFAULT_SPEED_MULTIPLIER,
            recipes_used: Vec::new(),
            last_recipe: None,
            remainder: None,
        }
    }
}

pub(in crate::world) fn recipes_used(tag: &Compound) -> Vec<(String, i32)> {
    let Some(Tag::Compound(used)) = tag.get("RecipesUsed") else {
        return Vec::new();
    };
    used.iter_java_order()
        .filter_map(|(key, count)| Some((identifier::parse(key)?, count.int_value()?)))
        .collect()
}

impl Furnace {
    pub fn load(&self, tag: &Compound) -> Furnace {
        let mut furnace = Furnace {
            name: custom_name(tag, "CustomName"),
            lock: lock::load(tag),
            cooking_timer: int_or(tag, "cooking_time_spent", 0),
            cooking_total_time: int_or(tag, "cooking_total_time", 0),
            lit_time_remaining: int_or(tag, "lit_time_remaining", 0),
            lit_total_time: int_or(tag, "lit_total_time", 0),
            speed_multiplier: tag.get("speed_multiplier").and_then(Tag::float_value).unwrap_or(DEFAULT_SPEED_MULTIPLIER),
            recipes_used: recipes_used(tag),
            last_recipe: self.last_recipe.clone(),
            remainder: self.remainder,
            ..Furnace::default()
        };
        load_items(tag, &mut furnace.items);
        furnace
    }

    pub fn apply_implicit(&mut self, view: &mut ItemView) {
        apply_base(view, &mut self.name, &mut self.lock, &mut self.items)
    }

    pub fn collect_implicit(&self, out: &mut Collected) {
        collect_base(out, self.name.as_deref(), self.lock.as_ref(), &self.items);
    }

    pub fn save(&self, tag: &mut Compound) {
        lock::save(self.lock.as_ref(), tag);
        if let Some(name) = &self.name {
            tag.insert("CustomName".to_owned(), component::encode(name));
        }
        tag.insert("cooking_time_spent".to_owned(), Tag::Int(self.cooking_timer));
        tag.insert("cooking_total_time".to_owned(), Tag::Int(self.cooking_total_time));
        tag.insert("lit_time_remaining".to_owned(), Tag::Int(self.lit_time_remaining));
        tag.insert("lit_total_time".to_owned(), Tag::Int(self.lit_total_time));
        tag.insert("speed_multiplier".to_owned(), Tag::Float(self.speed_multiplier));
        save_items(tag, &self.items, true);
        let mut used = Compound::new();
        for (recipe, count) in &self.recipes_used {
            used.insert(recipe.clone(), Tag::Int(*count));
        }
        tag.insert("RecipesUsed".to_owned(), Tag::Compound(used));
    }
}
