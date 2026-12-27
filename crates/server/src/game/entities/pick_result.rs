use std::collections::HashMap;
use std::sync::LazyLock;

use calcite_data::{entity_types, registry};
use calcite_items::{ItemStack, Patch};

use super::{Behavior, Entity, cushion, hanging};
use crate::game::spawn_eggs::egg_type;

const ITEMS: &str = "minecraft:item";

static SPAWN_EGGS: LazyLock<HashMap<usize, u32>> = LazyLock::new(|| {
    let items = registry(ITEMS).expect("vanilla has the item registry");
    (0..items.entries.len() as u32)
        .filter_map(|item| egg_type(&ItemStack::new(item, 1, Patch::default())).map(|kind| (kind, item)))
        .collect()
});

fn item(name: &str) -> Option<ItemStack> {
    let id = registry(ITEMS)?.id_of(name)? as u32;
    Some(ItemStack::new(id, 1, Patch::default()))
}

pub fn pick_result(entity: &Entity) -> Option<ItemStack> {
    let name = entity_types()[entity.kind].name;
    match name {
        "minecraft:end_crystal" | "minecraft:armor_stand" | "minecraft:painting" => item(name),
        "minecraft:leash_knot" => item("minecraft:lead"),
        "minecraft:spawner_minecart" => item("minecraft:minecart"),
        _ => match &entity.behavior {
            Behavior::Frame(_) => Some(hanging::frame::pick_result(entity)),
            Behavior::Cushion(_) => item(&cushion::item_name(cushion::color(entity))),
            Behavior::Boat(_) | Behavior::Minecart(_) | Behavior::Aircraft(_) => item(name),
            Behavior::Mob(_) => SPAWN_EGGS.get(&entity.kind).map(|&egg| ItemStack::new(egg, 1, Patch::default())),
            _ => None,
        },
    }
}
