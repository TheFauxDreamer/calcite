//! The Aether's block entities: the treasure chest's lock, the incubator and icestone.

use calcite_data::block_recipes::burn_times;
use calcite_data::identifier;
use calcite_items::{ItemStack, Value};
use calcite_nbt::{Compound, Tag};

use super::components::{Collected, ItemView, read};
use super::container::{apply_base, collect_base, load_items, save_items};
use super::furnace::recipes_used;
use super::{Pos, custom_name, int_or, lock};
use crate::game::component::{self, Component};

const LOCKED: &str = "aether:locked";
const DUNGEON_KIND: &str = "aether:dungeon_kind";
const BRONZE: &str = "aether:bronze";
const INCUBATOR_SIZE: usize = 2;
const FUEL: usize = 1;

/// What a `TreasureChestBlockEntity` adds to a chest.
#[derive(Clone, Debug, PartialEq)]
pub struct Treasure {
    pub locked: bool,
    pub kind: String,
}

impl Default for Treasure {
    fn default() -> Treasure {
        Treasure { locked: true, kind: BRONZE.to_owned() }
    }
}

impl Treasure {
    pub fn load(tag: &Compound) -> Treasure {
        Treasure {
            locked: tag.get("Locked").is_none_or(|locked| locked.byte_value().is_some_and(|locked| locked != 0)),
            kind: tag.string("Kind").and_then(identifier::parse).unwrap_or_else(|| BRONZE.to_owned()),
        }
    }

    pub fn save(&self, tag: &mut Compound) {
        tag.insert("Locked".to_owned(), Tag::Byte(i8::from(self.locked)));
        tag.insert("Kind".to_owned(), Tag::String(self.kind.clone()));
    }

    pub(super) fn apply_implicit(&mut self, view: &mut ItemView) {
        self.locked = view.get_tag(LOCKED).and_then(|locked| locked.byte_value()).is_none_or(|locked| locked != 0);
        self.kind = view.get_tag(DUNGEON_KIND).as_ref().and_then(dungeon_kind).unwrap_or_else(|| BRONZE.to_owned());
    }

    /// The Java collects every chest's kind as bronze.
    pub(super) fn collect_implicit(&self, out: &mut Collected) {
        out.set(LOCKED, read(LOCKED, &Tag::Byte(i8::from(self.locked))));
        out.set(DUNGEON_KIND, read(DUNGEON_KIND, &Tag::String(BRONZE.to_owned())));
    }

    /// `menu.aether.bronze_treasure_chest`, `aether.bronze_treasure_chest_locked`.
    pub fn title(&self) -> String {
        format!("menu.{}_treasure_chest", self.kind.replacen(':', ".", 1))
    }

    pub fn locked_message(&self) -> String {
        format!("{}_treasure_chest_locked", self.kind.replacen(':', ".", 1))
    }
}

fn dungeon_kind(tag: &Tag) -> Option<String> {
    match tag {
        Tag::String(kind) => identifier::parse(kind),
        _ => None,
    }
}

/// The dungeon whose chests a key opens.
pub fn key_kind(stack: &ItemStack) -> Option<String> {
    let mut view = ItemView::new(stack);
    view.get_tag(DUNGEON_KIND).as_ref().and_then(dungeon_kind)
}

/// `IncubatorBlockEntity`.
#[derive(Clone, Debug, PartialEq)]
pub struct Incubator {
    pub name: Option<Box<Component>>,
    pub items: Vec<Option<ItemStack>>,
    pub lock: Option<Value>,
    pub lit_time: i32,
    pub lit_duration: i32,
    pub progress: i32,
    pub total_time: i32,
    pub recipes_used: Vec<(String, i32)>,
    /// The last player to put an egg in, which is not saved.
    pub player: Option<u128>,
}

impl Default for Incubator {
    fn default() -> Incubator {
        Incubator {
            name: None,
            items: vec![None; INCUBATOR_SIZE],
            lock: None,
            lit_time: 0,
            lit_duration: 0,
            progress: 0,
            total_time: 0,
            recipes_used: Vec::new(),
            player: None,
        }
    }
}

pub fn incubator_burn_time(stack: Option<&ItemStack>) -> i32 {
    stack.filter(|stack| !stack.is_empty()).and_then(|stack| burn_times().incubator(stack.item)).unwrap_or(0)
}

impl Incubator {
    pub fn load(&self, tag: &Compound) -> Incubator {
        let mut incubator = Incubator {
            name: custom_name(tag, "CustomName"),
            lock: lock::load(tag),
            lit_time: int_or(tag, "LitTime", 0),
            progress: int_or(tag, "IncubationProgress", 0),
            total_time: int_or(tag, "IncubationTotalTime", 0),
            recipes_used: recipes_used(tag),
            player: self.player,
            ..Incubator::default()
        };
        load_items(tag, &mut incubator.items);
        incubator.lit_duration = incubator_burn_time(incubator.items[FUEL].as_ref());
        incubator
    }

    pub fn save(&self, tag: &mut Compound) {
        lock::save(self.lock.as_ref(), tag);
        if let Some(name) = &self.name {
            tag.insert("CustomName".to_owned(), component::encode(name));
        }
        tag.insert("LitTime".to_owned(), Tag::Int(self.lit_time));
        tag.insert("IncubationProgress".to_owned(), Tag::Int(self.progress));
        tag.insert("IncubationTotalTime".to_owned(), Tag::Int(self.total_time));
        save_items(tag, &self.items, true);
        let mut used = Compound::new();
        for (recipe, count) in &self.recipes_used {
            used.insert(recipe.clone(), Tag::Int(*count));
        }
        tag.insert("RecipesUsed".to_owned(), Tag::Compound(used));
    }

    pub(super) fn apply_implicit(&mut self, view: &mut ItemView) {
        apply_base(view, &mut self.name, &mut self.lock, &mut self.items);
    }

    pub(super) fn collect_implicit(&self, out: &mut Collected) {
        collect_base(out, self.name.as_deref(), self.lock.as_ref(), &self.items);
    }

    pub fn data(&self, [x, y, z]: Pos) -> [i32; 7] {
        [self.lit_time, self.lit_duration, self.progress, self.total_time, x, y, z]
    }
}

/// `IcestoneBlockEntity`: the frozen blocks broken nearby, and the ticks until each may freeze again. None of it is
/// saved.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Icestone {
    pub broken: Vec<(Pos, i32)>,
}
