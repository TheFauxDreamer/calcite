use calcite_items::{ItemStack, Stored, Value, component_id, decode_component, decode_component_map, encode_component, encode_component_map};
use calcite_nbt::{Compound, Tag};

use super::{
    BaseCommandBlock, Bookshelf, BlockEntity, COMPONENTS, CUSTOM_NAME_COMPONENT, Campfire, CommandBlock, Crafter, Data, Hopper, Shelf, container, decorated,
};

const ALWAYS_IMPLICIT: [&str; 2] = ["minecraft:block_entity_data", "minecraft:block_state"];

pub type ComponentMap = Vec<(u16, Value)>;

pub fn load(tag: &Compound) -> ComponentMap {
    tag.get(COMPONENTS).map(|map| decode_component_map(&Stored, map)).unwrap_or_default()
}

pub fn save(map: &[(u16, Value)]) -> Tag {
    encode_component_map(map)
}

pub fn same(first: &[(u16, Value)], second: &[(u16, Value)]) -> bool {
    first.len() == second.len() && first.iter().all(|entry| second.contains(entry))
}

pub fn read(name: &str, tag: &Tag) -> Option<Value> {
    decode_component(&Stored, id(name), tag).result_or_partial()
}

pub fn id(name: &str) -> u16 {
    component_id(name).unwrap_or_else(|| panic!("{name} is a vanilla component"))
}

pub fn set_in(map: &mut ComponentMap, name: &str, value: Option<Value>) {
    let component = id(name);
    let existing = map.iter().position(|(known, _)| *known == component);
    match (existing, value) {
        (Some(index), Some(value)) => map[index].1 = value,
        (None, Some(value)) => map.push((component, value)),
        (Some(index), None) => {
            map.remove(index);
        }
        (None, None) => {}
    }
}

pub struct ItemView<'a> {
    stack: &'a ItemStack,
    read: Vec<u16>,
}

impl<'a> ItemView<'a> {
    pub fn new(stack: &'a ItemStack) -> ItemView<'a> {
        ItemView {
            stack,
            read: ALWAYS_IMPLICIT.iter().map(|name| id(name)).collect(),
        }
    }

    pub fn get(&mut self, name: &str) -> Option<&'a Value> {
        self.read.push(id(name));
        self.stack.component(name)
    }

    pub fn get_tag(&mut self, name: &str) -> Option<Tag> {
        let value = self.get(name)?;
        Some(encode_component(id(name), value))
    }

    pub fn kept(self) -> ComponentMap {
        self.stack
            .patch
            .0
            .iter()
            .filter(|(component, _)| !self.read.contains(component))
            .filter_map(|(component, value)| Some((*component, value.clone()?)))
            .collect()
    }
}

pub struct Collected(ComponentMap);

impl Collected {
    pub fn new(stored: &[(u16, Value)]) -> Collected {
        Collected(stored.to_vec())
    }

    pub fn set(&mut self, name: &str, value: Option<Value>) {
        set_in(&mut self.0, name, value);
    }

    pub fn finish(self) -> ComponentMap {
        self.0
    }
}

impl BlockEntity {
    pub fn collect_components(&self) -> ComponentMap {
        let mut out = Collected::new(&self.components);
        match &self.data {
            Data::Container(container) | Data::Hopper(Hopper { container, .. }) | Data::Crafter(Crafter { container, .. }) => {
                container.collect_implicit(&mut out)
            }
            Data::Bookshelf(Bookshelf { books: items, .. }) | Data::Shelf(Shelf { items, .. }) | Data::Campfire(Campfire { food: items, .. }) => {
                items.collect_items(&mut out)
            }
            Data::Furnace(furnace) => furnace.collect_implicit(&mut out),
            Data::Brewing(stand) => stand.collect_implicit(&mut out),
            Data::Incubator(incubator) => incubator.collect_implicit(&mut out),
            Data::Smelter(smelter) => container::collect_base(&mut out, smelter.name.as_deref(), smelter.lock.as_ref(), &smelter.items),
            Data::Beacon(beacon) => beacon.collect_implicit(&mut out),
            Data::Sign(sign) => sign.collect_implicit(&mut out),
            Data::Pot(pot) => pot.collect_implicit(&mut out),
            Data::Beehive(hive) => hive.collect_implicit(&mut out),
            Data::Named(name) | Data::CommandBlock(CommandBlock { base: BaseCommandBlock { custom_name: name, .. }, .. }) => {
                out.set(CUSTOM_NAME_COMPONENT, name.as_deref().map(decorated::name_value))
            }
            Data::Banner(banner) => banner.collect_implicit(&mut out),
            Data::Skull(skull) => skull.collect_implicit(&mut out),
            _ => {}
        }
        out.finish()
    }

    pub fn apply_components(&mut self, stack: &ItemStack) {
        let mut view = ItemView::new(stack);
        match &mut self.data {
            Data::Container(container) | Data::Hopper(Hopper { container, .. }) | Data::Crafter(Crafter { container, .. }) => {
                container.apply_implicit(&mut view)
            }
            Data::Bookshelf(Bookshelf { books: items, .. }) | Data::Shelf(Shelf { items, .. }) | Data::Campfire(Campfire { food: items, .. }) => {
                items.apply_items(&mut view)
            }
            Data::Furnace(furnace) => furnace.apply_implicit(&mut view),
            Data::Brewing(stand) => stand.apply_implicit(&mut view),
            Data::Incubator(incubator) => incubator.apply_implicit(&mut view),
            Data::Smelter(smelter) => container::apply_base(&mut view, &mut smelter.name, &mut smelter.lock, &mut smelter.items),
            Data::Beacon(beacon) => beacon.apply_implicit(&mut view),
            Data::Sign(sign) => sign.apply_implicit(&mut view),
            Data::Pot(pot) => pot.apply_implicit(&mut view),
            Data::Beehive(hive) => hive.apply_implicit(&mut view),
            Data::Named(name) | Data::CommandBlock(CommandBlock { base: BaseCommandBlock { custom_name: name, .. }, .. }) => *name = container::implicit_name(&mut view),
            Data::Banner(banner) => banner.apply_implicit(&mut view),
            Data::Skull(skull) => skull.apply_implicit(&mut view),
            _ => {}
        }
        self.components = view.kept();
    }
}
