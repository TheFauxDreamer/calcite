//! Immersive Aircraft 1.7.0, for a modpack build that has it: its config, the aircraft and upgrades its data packs
//! describe, and its network messages. The aircraft themselves are in `game/entities/aircraft`.

pub mod boarding;
pub mod config;
pub mod data;
pub mod fuel;
pub mod matrix;
pub mod messages;
pub mod slots;

use std::sync::LazyLock;

use calcite_data::{entity_type_id, registry};
use calcite_items::ItemStack;

pub const NAMESPACE: &str = "immersive_aircraft";
const ITEMS: &str = "minecraft:item";

/// The seven aircraft, which behave differently in the air.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    Airship,
    CargoAirship,
    Warship,
    Biplane,
    Gyrodyne,
    Quadrocopter,
    BambooHopper,
}

const MODELS: [(Model, &str); 7] = [
    (Model::Airship, "immersive_aircraft:airship"),
    (Model::CargoAirship, "immersive_aircraft:cargo_airship"),
    (Model::Warship, "immersive_aircraft:warship"),
    (Model::Biplane, "immersive_aircraft:biplane"),
    (Model::Gyrodyne, "immersive_aircraft:gyrodyne"),
    (Model::Quadrocopter, "immersive_aircraft:quadrocopter"),
    (Model::BambooHopper, "immersive_aircraft:bamboo_hopper"),
];

/// Each aircraft with its entity type and its item.
static AIRCRAFT: LazyLock<Vec<(Model, usize, u32)>> = LazyLock::new(|| {
    let Some(items) = registry(ITEMS) else {
        return Vec::new();
    };
    MODELS.iter().filter_map(|(model, name)| Some((*model, entity_type_id(name)?, u32::try_from(items.id_of(name)?).ok()?))).collect()
});

/// Whether this build has Immersive Aircraft.
pub fn present() -> bool {
    !AIRCRAFT.is_empty()
}

/// Which aircraft an entity type is.
pub fn model(kind: usize) -> Option<Model> {
    AIRCRAFT.iter().find(|(_, known, _)| *known == kind).map(|(model, ..)| *model)
}

/// The entity type an aircraft item places.
pub fn placed_by(item: u32) -> Option<usize> {
    AIRCRAFT.iter().find(|(.., known)| *known == item).map(|(_, kind, _)| *kind)
}

/// `asItem`.
pub fn item_of(kind: usize) -> Option<u32> {
    AIRCRAFT.iter().find(|(_, known, _)| *known == kind).map(|(.., item)| *item)
}

/// The weapon items, with the mounts each uses (`WeaponItem.getMountType`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weapon {
    RotaryCannon,
    HeavyCrossbow,
    Telescope,
    BombBay,
}

const WEAPONS: [(Weapon, &str); 4] = [
    (Weapon::RotaryCannon, "immersive_aircraft:rotary_cannon"),
    (Weapon::HeavyCrossbow, "immersive_aircraft:heavy_crossbow"),
    (Weapon::Telescope, "immersive_aircraft:telescope"),
    (Weapon::BombBay, "immersive_aircraft:bomb_bay"),
];

static WEAPON_ITEMS: LazyLock<Vec<(Weapon, u32)>> = LazyLock::new(|| {
    let Some(items) = registry(ITEMS) else {
        return Vec::new();
    };
    WEAPONS.iter().filter_map(|(weapon, name)| Some((*weapon, u32::try_from(items.id_of(name)?).ok()?))).collect()
});

impl Weapon {
    pub fn of(stack: &ItemStack) -> Option<Weapon> {
        WEAPON_ITEMS.iter().find(|(_, item)| *item == stack.item).map(|(weapon, _)| *weapon)
    }

    pub fn stack(self) -> ItemStack {
        let item = WEAPON_ITEMS.iter().find(|(weapon, _)| *weapon == self).map_or(0, |(_, item)| *item);
        ItemStack::new(item, 1, calcite_items::Patch::default())
    }

    pub fn mount(self) -> data::MountType {
        match self {
            Weapon::RotaryCannon | Weapon::Telescope => data::MountType::Rotating,
            Weapon::HeavyCrossbow => data::MountType::Front,
            Weapon::BombBay => data::MountType::Drop,
        }
    }
}

/// The name of an item, as the config's lists have it.
pub fn item_name(item: u32) -> &'static str {
    registry(ITEMS).and_then(|items| items.name_of(item as usize)).unwrap_or("minecraft:air")
}
