use calcite_data::{CookingKind, registry};
use calcite_items::EquipmentSlot;

use super::stations::Station;
use crate::world::blocks::Pos;
use crate::world::cooking::is_aether_machine;
use crate::world::modded::betterend::SMELTER_SIZE;

const MENU_TYPES: &str = "minecraft:menu";
const ROW: usize = 9;
const MAIN_SLOTS: usize = 27;
const HOTBAR_SLOTS: usize = 9;
const STANDARD_SLOTS: usize = MAIN_SLOTS + HOTBAR_SLOTS;
const CHEST_SIZE: usize = 27;
const DISPENSER_SIZE: usize = 9;
const HOPPER_SIZE: usize = 5;
const BREWING_SIZE: usize = 5;
const BREWING_DATA: usize = 4;
const BOTTLE_SLOTS: usize = 3;
const REAGENT_SLOT: usize = 3;
const FURNACE_SIZE: usize = 3;
const FURNACE_DATA: usize = 4;
const INCUBATOR_SIZE: usize = 2;
const INCUBATOR_DATA: usize = 7;
const LECTERN_SLOTS: usize = 1;
const LECTERN_DATA: usize = 1;
const JUKEBOX_DATA: usize = 1;
const CRAFTER_SIZE: usize = 9;
const CRAFTER_DATA: usize = 10;
const MERCHANT_PAYMENTS: usize = 2;
const INVENTORY_SLOTS: usize = 46;
const CRAFTING_SLOTS: usize = 46;
const ARMOR: [EquipmentSlot; 4] = [
    EquipmentSlot::Head,
    EquipmentSlot::Chest,
    EquipmentSlot::Legs,
    EquipmentSlot::Feet,
];
const MOUNT_GEAR: [EquipmentSlot; 2] = [EquipmentSlot::Saddle, EquipmentSlot::Body];
const MOUNT_ROWS: usize = 3;
const ACCESSORIES_SLOTS: usize = 54;
const HEAD_CONTAINER_SLOT: usize = 39;
pub const OFFHAND_CONTAINER_SLOT: usize = 40;

pub const RESULT_SLOT: usize = 0;
pub const CRAFT_START: usize = 1;
pub const ARMOR_START: usize = 5;
pub const ARMOR_END: usize = 9;
pub const MAIN_START: usize = 9;
pub const MAIN_END: usize = 36;
pub const HOTBAR_START: usize = 36;
pub const HOTBAR_END: usize = 45;
pub const OFFHAND_SLOT: usize = 45;

/// Where the parts of The Aether's accessories menu start.
pub const ACCESSORY_START: usize = 5;
pub const ACCESSORY_ARMOR_START: usize = 13;
pub const ACCESSORY_MAIN_START: usize = 17;
pub const ACCESSORY_HOTBAR_START: usize = 44;
pub const ACCESSORY_OFFHAND: usize = 53;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Storage {
    Block(Pos),
    Double(Pos, Pos),
    Ender(Pos),
    Entity(i32),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Inventory,
    Crafting(Pos),
    Chest { rows: usize, storage: Storage, jukebox: Option<(Pos, u64)> },
    ShulkerBox(Pos),
    Dispenser(Pos),
    Hopper(Pos),
    HopperCart(i32),
    Brewing(Pos),
    Furnace { pos: Pos, cooking: CookingKind },
    /// The Aether's incubator.
    Incubator(Pos),
    /// Better End's End stone smelter.
    Smelter(Pos),
    Station { pos: Pos, station: Station },
    Lectern(Pos),
    Crafter(Pos),
    Mount { id: i32, columns: usize, inventory: u32 },
    Merchant(i32),
    /// Simple Backpacks: the backpack in this slot of the player's inventory.
    Backpack { rows: usize, slot: usize },
    /// Immersive Aircraft: the inventory of the aircraft with this id, by its entity type and how many slots it has.
    Aircraft { id: i32, vehicle: usize, size: usize },
    /// The Aether's inventory screen with the accessory slots, `AetherAccessoriesMenu`.
    Accessories,
    /// The Aether's Book of Lore.
    LoreBook,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    Result,
    Craft(usize),
    Inventory(usize),
    Block(Pos, usize),
    Ender(usize),
    Entity(i32, usize),
    Gear(i32, EquipmentSlot),
    Backpack(usize),
    Accessory(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rule {
    Plain,
    Result,
    Craft,
    Armor(EquipmentSlot),
    Offhand,
    Shulker,
    Fuel,
    /// The fuel slot of The Aether's altar or freezer.
    MachineFuel(CookingKind),
    IncubatorEgg,
    IncubatorFuel,
    /// The fuel slot of Better End's smelter.
    SmelterFuel,
    FurnaceResult,
    Potion,
    Reagent,
    BrewingFuel,
    Input(Station, usize),
    Product(Station),
    Lectern,
    CrafterGrid(usize),
    Preview,
    Gear(EquipmentSlot),
    Payment,
    Trade,
    Backpack,
    /// The slot of an aircraft of this entity type.
    Aircraft(usize, usize),
    /// The inventory slot holding the open backpack.
    Locked,
    /// A slot for one of The Aether's accessories.
    Accessory(usize),
    /// The slot of the Book of Lore.
    Lore,
}

fn standard(offset: usize) -> Place {
    if offset < MAIN_SLOTS {
        Place::Inventory(HOTBAR_SLOTS + offset)
    } else {
        Place::Inventory(offset - MAIN_SLOTS)
    }
}

impl Storage {
    fn place(self, index: usize) -> Place {
        match self {
            Storage::Block(pos) => Place::Block(pos, index),
            Storage::Double(first, _) if index < CHEST_SIZE => Place::Block(first, index),
            Storage::Double(_, second) => Place::Block(second, index - CHEST_SIZE),
            Storage::Ender(_) => Place::Ender(index),
            Storage::Entity(id) => Place::Entity(id, index),
        }
    }

    pub fn positions(self) -> Vec<Pos> {
        match self {
            Storage::Block(pos) | Storage::Ender(pos) => vec![pos],
            Storage::Double(first, second) => vec![first, second],
            Storage::Entity(_) => Vec::new(),
        }
    }
}

impl Kind {
    pub fn slot_count(self) -> usize {
        match self {
            Kind::Inventory => INVENTORY_SLOTS,
            Kind::Crafting(_) => CRAFTING_SLOTS,
            Kind::Accessories => ACCESSORIES_SLOTS,
            Kind::Lectern(_) => LECTERN_SLOTS,
            Kind::Crafter(_) => CRAFTER_SIZE + STANDARD_SLOTS + 1,
            _ => self.container_size() + STANDARD_SLOTS,
        }
    }

    pub fn container_size(self) -> usize {
        match self {
            Kind::Inventory | Kind::Crafting(_) | Kind::Accessories => 0,
            Kind::Chest { rows, .. } | Kind::Backpack { rows, .. } => rows * ROW,
            Kind::ShulkerBox(_) => CHEST_SIZE,
            Kind::Dispenser(_) => DISPENSER_SIZE,
            Kind::Hopper(_) | Kind::HopperCart(_) => HOPPER_SIZE,
            Kind::Brewing(_) => BREWING_SIZE,
            Kind::Furnace { .. } => FURNACE_SIZE,
            Kind::Incubator(_) => INCUBATOR_SIZE,
            Kind::Smelter(_) => SMELTER_SIZE,
            Kind::Station { station, .. } => station.inputs() + usize::from(station.has_result()),
            Kind::Lectern(_) => LECTERN_SLOTS,
            Kind::Crafter(_) => CRAFTER_SIZE,
            Kind::Mount { columns, .. } => MOUNT_GEAR.len() + columns * MOUNT_ROWS,
            Kind::Merchant(_) => MERCHANT_PAYMENTS + 1,
            Kind::Aircraft { size, .. } => size,
            Kind::LoreBook => 1,
        }
    }

    pub fn input_count(self) -> usize {
        match self {
            Kind::Inventory | Kind::Crafting(_) | Kind::Accessories => self.grid_size() * self.grid_size(),
            Kind::LoreBook => 1,
            Kind::Station { station, .. } => station.inputs(),
            Kind::Merchant(_) => MERCHANT_PAYMENTS,
            _ => 0,
        }
    }

    pub fn data_count(self) -> usize {
        match self {
            Kind::Furnace { .. } | Kind::Smelter(_) => FURNACE_DATA,
            Kind::Incubator(_) => INCUBATOR_DATA,
            Kind::Brewing(_) => BREWING_DATA,
            Kind::Station { station, .. } => station.data_count(),
            Kind::Lectern(_) => LECTERN_DATA,
            Kind::Crafter(_) => CRAFTER_DATA,
            Kind::Chest { jukebox: Some(_), .. } => JUKEBOX_DATA,
            _ => 0,
        }
    }

    pub fn grid_size(self) -> usize {
        match self {
            Kind::Crafting(_) => 3,
            _ => 2,
        }
    }

    pub fn crafts(self) -> bool {
        matches!(self, Kind::Inventory | Kind::Crafting(_) | Kind::Accessories)
    }

    pub fn menu_type(self) -> i32 {
        let name = match self {
            Kind::Inventory => return -1,
            Kind::Crafting(_) => "minecraft:crafting",
            Kind::Chest { jukebox: Some(_), .. } => "minecraft:jukebox",
            Kind::Chest { rows, .. } | Kind::Backpack { rows, .. } => match rows {
                1 => "minecraft:generic_9x1",
                2 => "minecraft:generic_9x2",
                3 => "minecraft:generic_9x3",
                4 => "minecraft:generic_9x4",
                5 => "minecraft:generic_9x5",
                _ => "minecraft:generic_9x6",
            },
            Kind::ShulkerBox(_) => "minecraft:shulker_box",
            Kind::Dispenser(_) => "minecraft:generic_3x3",
            Kind::Hopper(_) | Kind::HopperCart(_) => "minecraft:hopper",
            Kind::Brewing(_) => "minecraft:brewing_stand",
            Kind::Furnace { cooking, .. } => match cooking {
                CookingKind::Blasting => "minecraft:blast_furnace",
                CookingKind::Smoking => "minecraft:smoker",
                CookingKind::Smelting | CookingKind::Campfire => "minecraft:furnace",
                CookingKind::Altar => "aether:altar",
                CookingKind::Freezer => "aether:freezer",
            },
            Kind::Incubator(_) => "aether:incubator",
            Kind::Smelter(_) => "betterend:end_stone_smelter",
            Kind::Station { station, .. } => station.menu_type(),
            Kind::Lectern(_) => "minecraft:lectern",
            Kind::Crafter(_) => "minecraft:crafter_3x3",
            Kind::Mount { .. } | Kind::Aircraft { .. } => return -1,
            Kind::Merchant(_) => "minecraft:merchant",
            Kind::Accessories => "aether:accessories",
            Kind::LoreBook => "aether:book_of_lore",
        };
        registry(MENU_TYPES)
            .and_then(|types| types.id_of(name))
            .expect("menu types come from the registry") as i32
    }

    pub fn slot(self, index: usize) -> (Place, Rule) {
        match self {
            Kind::Inventory => inventory_slot(index),
            Kind::Crafting(_) => match index {
                RESULT_SLOT => (Place::Result, Rule::Result),
                1..10 => (Place::Craft(index - CRAFT_START), Rule::Craft),
                _ => (standard(index - 10), Rule::Plain),
            },
            Kind::Chest { storage, .. } => self.container_slot(index, |slot| storage.place(slot), Rule::Plain),
            Kind::ShulkerBox(pos) => self.container_slot(index, |slot| Place::Block(pos, slot), Rule::Shulker),
            Kind::Dispenser(pos) | Kind::Hopper(pos) => self.container_slot(index, |slot| Place::Block(pos, slot), Rule::Plain),
            Kind::HopperCart(id) => self.container_slot(index, |slot| Place::Entity(id, slot), Rule::Plain),
            Kind::Brewing(pos) => {
                let rule = match index {
                    0..BOTTLE_SLOTS => Rule::Potion,
                    REAGENT_SLOT => Rule::Reagent,
                    _ => Rule::BrewingFuel,
                };
                self.container_slot(index, |slot| Place::Block(pos, slot), rule)
            }
            Kind::Incubator(pos) => self.container_slot(index, |slot| Place::Block(pos, slot), if index == 0 { Rule::IncubatorEgg } else { Rule::IncubatorFuel }),
            Kind::Smelter(pos) => {
                let rule = match index {
                    2 => Rule::SmelterFuel,
                    3 => Rule::FurnaceResult,
                    _ => Rule::Plain,
                };
                self.container_slot(index, |slot| Place::Block(pos, slot), rule)
            }
            Kind::Furnace { pos, cooking } => {
                let rule = match index {
                    1 if is_aether_machine(cooking) => Rule::MachineFuel(cooking),
                    1 => Rule::Fuel,
                    2 => Rule::FurnaceResult,
                    _ => Rule::Plain,
                };
                self.container_slot(index, |slot| Place::Block(pos, slot), rule)
            }
            Kind::Station { station, .. } => match index {
                _ if index < station.inputs() => (Place::Craft(index), Rule::Input(station, index)),
                _ if index < self.container_size() => (Place::Result, Rule::Product(station)),
                _ => (standard(index - self.container_size()), Rule::Plain),
            },
            Kind::Lectern(pos) => (Place::Block(pos, index), Rule::Lectern),
            Kind::Crafter(pos) => match index {
                0..CRAFTER_SIZE => (Place::Block(pos, index), Rule::CrafterGrid(index)),
                _ if index < CRAFTER_SIZE + STANDARD_SLOTS => (standard(index - CRAFTER_SIZE), Rule::Plain),
                _ => (Place::Result, Rule::Preview),
            },
            Kind::Mount { id, .. } => match MOUNT_GEAR.get(index) {
                Some(&slot) => (Place::Gear(id, slot), Rule::Gear(slot)),
                None => self.container_slot(index, |slot| Place::Entity(id, slot), Rule::Plain),
            },
            Kind::Merchant(_) => match index {
                0..MERCHANT_PAYMENTS => (Place::Craft(index), Rule::Payment),
                MERCHANT_PAYMENTS => (Place::Result, Rule::Trade),
                _ => (standard(index - self.container_size()), Rule::Plain),
            },
            Kind::Aircraft { id, vehicle, .. } => self.container_slot(index, |slot| Place::Entity(id, slot), Rule::Aircraft(vehicle, index)),
            Kind::Backpack { slot, .. } => match self.container_slot(index, Place::Backpack, Rule::Backpack) {
                (place, _) if place == Place::Inventory(slot) => (place, Rule::Locked),
                other => other,
            },
            Kind::Accessories => accessories_slot(index),
            Kind::LoreBook => self.container_slot(index, Place::Craft, Rule::Lore),
        }
    }

    fn container_slot(self, index: usize, place: impl Fn(usize) -> Place, rule: Rule) -> (Place, Rule) {
        let size = self.container_size();
        if index < size {
            (place(index), rule)
        } else {
            (standard(index - size), Rule::Plain)
        }
    }
}

pub fn gear_index(slot: EquipmentSlot) -> usize {
    MOUNT_GEAR.iter().position(|&gear| gear == slot).expect("only mount gear slots have a gear index")
}

fn inventory_slot(index: usize) -> (Place, Rule) {
    match index {
        RESULT_SLOT => (Place::Result, Rule::Result),
        CRAFT_START..ARMOR_START => (Place::Craft(index - CRAFT_START), Rule::Craft),
        ARMOR_START..ARMOR_END => (
            Place::Inventory(HEAD_CONTAINER_SLOT - (index - ARMOR_START)),
            Rule::Armor(ARMOR[index - ARMOR_START]),
        ),
        MAIN_START..MAIN_END => (Place::Inventory(index), Rule::Plain),
        HOTBAR_START..HOTBAR_END => (Place::Inventory(index - HOTBAR_START), Rule::Plain),
        _ => (Place::Inventory(OFFHAND_CONTAINER_SLOT), Rule::Offhand),
    }
}

fn accessories_slot(index: usize) -> (Place, Rule) {
    match index {
        RESULT_SLOT => (Place::Result, Rule::Result),
        CRAFT_START..ACCESSORY_START => (Place::Craft(index - CRAFT_START), Rule::Craft),
        ACCESSORY_START..ACCESSORY_ARMOR_START => (Place::Accessory(index - ACCESSORY_START), Rule::Accessory(index - ACCESSORY_START)),
        ACCESSORY_ARMOR_START..ACCESSORY_MAIN_START => {
            let armor = index - ACCESSORY_ARMOR_START;
            (Place::Inventory(HEAD_CONTAINER_SLOT - armor), Rule::Armor(ARMOR[armor]))
        }
        ACCESSORY_MAIN_START..ACCESSORY_OFFHAND => (standard(index - ACCESSORY_MAIN_START), Rule::Plain),
        _ => (Place::Inventory(OFFHAND_CONTAINER_SLOT), Rule::Offhand),
    }
}
