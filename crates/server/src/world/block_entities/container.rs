use calcite_data::identifier;
use calcite_items::{ItemStack, Value};
use calcite_nbt::{Compound, Tag};

use super::components::{Collected, ItemView, read};
use super::{Treasure, custom_name, decode_text, decorated, lock};
use crate::game::component::{self, Component};

const CONTAINER_COMPONENT: &str = "minecraft:container";
const CONTAINER_LOOT_COMPONENT: &str = "minecraft:container_loot";
const CUSTOM_NAME_COMPONENT: &str = "minecraft:custom_name";

#[derive(Clone, Debug, PartialEq)]
pub struct LootTable {
    pub table: String,
    pub seed: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Container {
    pub name: Option<Box<Component>>,
    pub loot: Option<LootTable>,
    pub items: Vec<Option<ItemStack>>,
    pub lock: Option<Value>,
    also_when_empty: bool,
    /// What The Aether's treasure chests have besides.
    pub treasure: Option<Box<Treasure>>,
}

impl Container {
    pub fn new(size: usize, also_when_empty: bool) -> Container {
        Container {
            name: None,
            loot: None,
            items: vec![None; size],
            lock: None,
            also_when_empty,
            treasure: None,
        }
    }

    pub fn treasure(size: usize) -> Container {
        Container { treasure: Some(Box::default()), ..Container::new(size, true) }
    }

    pub fn load_treasure(tag: &Compound, size: usize) -> Container {
        Container { treasure: Some(Box::new(Treasure::load(tag))), ..Container::load(tag, size, true) }
    }

    pub fn load(tag: &Compound, size: usize, also_when_empty: bool) -> Container {
        let mut container = Container::new(size, also_when_empty);
        container.lock = lock::load(tag);
        container.name = custom_name(tag, "CustomName");
        container.loot = loot_table(tag);
        if container.loot.is_none() {
            load_items(tag, &mut container.items);
        }
        container
    }

    pub fn apply_implicit(&mut self, view: &mut ItemView) {
        if let Some(treasure) = &mut self.treasure {
            treasure.apply_implicit(view);
        }
        apply_base(view, &mut self.name, &mut self.lock, &mut self.items);
        if let Some(loot) = view.get_tag(CONTAINER_LOOT_COMPONENT)
            && let Tag::Compound(loot) = loot
            && let Some(table) = loot.string("loot_table").and_then(identifier::parse)
        {
            self.loot = Some(LootTable { table, seed: loot.long("seed").unwrap_or(0) });
        }
    }

    pub fn apply_items(&mut self, view: &mut ItemView) {
        copy_into(view, &mut self.items);
    }

    pub(super) fn load_items(&mut self, tag: &Compound) {
        load_items(tag, &mut self.items);
    }

    pub fn save(&self, tag: &mut Compound) {
        if let Some(treasure) = &self.treasure {
            treasure.save(tag);
        }
        lock::save(self.lock.as_ref(), tag);
        if let Some(name) = &self.name {
            tag.insert("CustomName".to_owned(), component::encode(name));
        }
        if let Some(loot) = &self.loot {
            tag.insert("LootTable".to_owned(), Tag::String(loot.table.clone()));
            if loot.seed != 0 {
                tag.insert("LootTableSeed".to_owned(), Tag::Long(loot.seed));
            }
            return;
        }
        save_items(tag, &self.items, self.also_when_empty);
    }

    pub fn collect_implicit(&self, out: &mut Collected) {
        collect_base(out, self.name.as_deref(), self.lock.as_ref(), &self.items);
        if let Some(treasure) = &self.treasure {
            treasure.collect_implicit(out);
        }
        if let Some(loot) = &self.loot {
            let mut tag = Compound::new();
            tag.insert("loot_table".to_owned(), Tag::String(loot.table.clone()));
            tag.insert("seed".to_owned(), Tag::Long(loot.seed));
            out.set(CONTAINER_LOOT_COMPONENT, read(CONTAINER_LOOT_COMPONENT, &Tag::Compound(tag)));
        }
    }

    pub fn collect_items(&self, out: &mut Collected) {
        out.set(CONTAINER_COMPONENT, contents(&self.items));
    }
}

pub fn apply_base(
    view: &mut ItemView,
    name: &mut Option<Box<Component>>,
    lock: &mut Option<Value>,
    items: &mut [Option<ItemStack>],
) {
    *name = implicit_name(view);
    *lock = lock::apply(view);
    copy_into(view, items);
}

pub fn collect_base(out: &mut Collected, name: Option<&Component>, lock: Option<&Value>, items: &[Option<ItemStack>]) {
    out.set(CUSTOM_NAME_COMPONENT, name.map(decorated::name_value));
    lock::collect(out, lock);
    out.set(CONTAINER_COMPONENT, contents(items));
}

/// `BaseContainerBlockEntity.loadAdditional`, and the items its children load.
pub fn load_base(tag: &Compound, items: &mut [Option<ItemStack>]) -> (Option<Box<Component>>, Option<Value>) {
    load_items(tag, items);
    (custom_name(tag, "CustomName"), lock::load(tag))
}

pub fn save_base(tag: &mut Compound, (name, lock): (Option<&Component>, Option<&Value>), items: &[Option<ItemStack>]) {
    lock::save(lock, tag);
    if let Some(name) = name {
        tag.insert("CustomName".to_owned(), component::encode(name));
    }
    save_items(tag, items, true);
}

pub fn implicit_name(view: &mut ItemView) -> Option<Box<Component>> {
    view.get_tag(CUSTOM_NAME_COMPONENT).and_then(|name| decode_text(&name)).map(Box::new)
}

pub fn copy_into(view: &mut ItemView, items: &mut [Option<ItemStack>]) {
    items.iter_mut().for_each(|item| *item = None);
    let Some(Tag::List(entries)) = view.get_tag(CONTAINER_COMPONENT) else {
        return;
    };
    for entry in entries {
        let Tag::Compound(entry) = entry else {
            continue;
        };
        let slot = entry.int("slot").and_then(|slot| usize::try_from(slot).ok());
        if let (Some(slot), Some(stack)) = (slot, entry.get("item").and_then(ItemStack::decode))
            && let Some(item) = items.get_mut(slot)
        {
            *item = Some(stack);
        }
    }
}

pub fn contents(items: &[Option<ItemStack>]) -> Option<Value> {
    let slots: Vec<Tag> = items
        .iter()
        .enumerate()
        .filter_map(|(slot, stack)| {
            let stack = stack.as_ref().filter(|stack| !stack.is_empty())?;
            let mut entry = Compound::new();
            entry.insert("slot".to_owned(), Tag::Int(slot as i32));
            entry.insert("item".to_owned(), stack.encode_template());
            Some(Tag::Compound(entry))
        })
        .collect();
    read(CONTAINER_COMPONENT, &Tag::List(slots))
}

fn loot_table(tag: &Compound) -> Option<LootTable> {
    let table = match tag.get("LootTable") {
        Some(Tag::String(table)) => identifier::parse(table)?,
        _ => return None,
    };
    let seed = tag.get("LootTableSeed").and_then(Tag::long_value).unwrap_or(0);
    Some(LootTable { table, seed })
}

pub fn load_items(tag: &Compound, items: &mut [Option<ItemStack>]) {
    let Some(Tag::List(entries)) = tag.get("Items") else {
        return;
    };
    for (slot, stack) in entries.iter().filter_map(ItemStack::decode_slotted) {
        if let Some(item) = items.get_mut(usize::from(slot)) {
            *item = Some(stack);
        }
    }
}

pub fn save_items(tag: &mut Compound, items: &[Option<ItemStack>], also_when_empty: bool) {
    let list: Vec<Tag> = items
        .iter()
        .enumerate()
        .filter_map(|(slot, stack)| Some(ItemStack::encode_slotted(slot as u8, stack.as_ref()?)))
        .collect();
    if !list.is_empty() || also_when_empty {
        tag.insert("Items".to_owned(), Tag::List(list));
    }
}
