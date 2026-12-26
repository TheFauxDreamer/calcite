//! Weapons: what is mounted in the slots, who may fire it, and where its shots leave. `Game` makes the shots.

use calcite_items::ItemStack;

use super::seats::{GUNNER_SEAT, gunner_position, transform};
use super::{capacity, own, own_mut, passenger_in, pilot, speed, state, vehicle};
use crate::game::entities::entity::Entity;
use crate::modded::aircraft::config::{Table, config};
use crate::modded::aircraft::data::{Mount, SlotKind};
use crate::modded::aircraft::matrix::{Matrix4, Quaternion};
use crate::modded::aircraft::{Model, Weapon, item_name};

/// The slot and index a client names for the warship's turret.
const TURRET: i32 = -1;
const TURRET_VELOCITY: f32 = 5.0;

/// What a weapon has left of the last ammunition it took. A weapon made anew has nothing left.
#[derive(Clone, Default)]
pub struct Loaded {
    ammo: i32,
    ammo_stack: Option<ItemStack>,
}

/// The weapon in a slot, once for each of its mounts, with the stack it was made for.
pub struct Armed {
    slot: usize,
    weapon: Weapon,
    stack: ItemStack,
    guns: Vec<(Mount, Loaded)>,
}

/// One weapon of an aircraft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gun {
    Turret,
    Mounted { armed: usize, index: usize },
}

pub struct Shot {
    pub weapon: Weapon,
    /// The weapon's own stack, which a crossbow's bolt remembers.
    pub stack: ItemStack,
    pub ammo: Option<ItemStack>,
    pub position: [f32; 3],
    pub speed: [f64; 3],
    pub velocity: f32,
}

pub enum Fired {
    Nothing,
    OutOfAmmo,
    Shot(Box<Shot>),
}

/// Makes the weapons of slots whose stack changed anew.
pub fn mount_weapons(entity: &mut Entity) {
    let vehicle = vehicle(entity);
    let aircraft = own_mut(entity);
    for slot in vehicle.slots_of(&SlotKind::Weapon) {
        let stack = aircraft.cargo.items.get(slot).and_then(Option::as_ref).filter(|stack| !stack.is_empty());
        let known = aircraft.weapons.iter().position(|armed| armed.slot == slot);
        let Some(stack) = stack else {
            if let Some(known) = known {
                aircraft.weapons.remove(known);
            }
            continue;
        };
        if known.is_some_and(|known| aircraft.weapons[known].stack == *stack && !aircraft.weapons[known].guns.is_empty()) {
            continue;
        }
        let Some(weapon) = Weapon::of(stack) else {
            continue;
        };
        let guns = vehicle.mounts_of(slot, weapon.mount()).iter().map(|mount| (*mount, Loaded::default())).collect();
        let armed = Armed { slot, weapon, stack: stack.clone(), guns };
        match known {
            Some(known) => aircraft.weapons[known] = armed,
            None => aircraft.weapons.push(armed),
        }
    }
}

/// `getGunner`: weapons are the last passengers' first, and the pilot's where nobody sits.
fn gunner_of(entity: &Entity, weapon_slot: usize) -> Option<i32> {
    let seat = capacity(entity).saturating_sub(1 + weapon_slot);
    passenger_in(entity, seat).or_else(|| pilot(entity)).map(|rider| rider.id)
}

/// `canFireWeapon`: the weapon a client names, if the rider is the one who fires it.
pub fn gun(entity: &Entity, rider: i32, slot: i32, index: i32) -> Option<Gun> {
    let aircraft = state(entity)?;
    if aircraft.model == Model::Warship && passenger_in(entity, GUNNER_SEAT).is_some_and(|gunner| gunner.id == rider) {
        return (slot == TURRET && index == TURRET).then_some(Gun::Turret);
    }
    let (slot, index) = (usize::try_from(slot).ok()?, usize::try_from(index).ok()?);
    let armed = aircraft.weapons.iter().position(|armed| armed.slot == slot)?;
    let place = vehicle(entity).slots_of(&SlotKind::Weapon).position(|weapon| weapon == slot)?;
    let theirs = entity.passengers.contains(&rider) && gunner_of(entity, place) == Some(rider);
    (theirs && index < aircraft.weapons[armed].guns.len()).then_some(Gun::Mounted { armed, index })
}

/// `getMount().transform()`. The turret's turns with whoever sits at it.
fn mount_of(entity: &Entity, gun: Gun) -> Matrix4 {
    match gun {
        Gun::Turret => {
            let [yaw, pitch] = own(entity).turret.map(|turret| turret.now());
            let radians = |degrees: f32| f64::from(degrees).to_radians() as f32;
            Matrix4::placed(gunner_position(entity), Quaternion::from_xyz([radians(pitch), radians(-yaw), 0.0]))
        }
        Gun::Mounted { armed, index } => own(entity).weapons[armed].guns[index].0.transform,
    }
}

/// `getBarrelOffset` and `getBarrelLength`.
fn barrel(weapon: Weapon) -> ([f32; 3], f32) {
    match weapon {
        Weapon::RotaryCannon | Weapon::Telescope => ([0.0, 0.825, -0.375], 1.0),
        Weapon::HeavyCrossbow => ([0.0, 0.3, 0.0], 1.25),
        Weapon::BombBay => ([0.0, -0.8, 0.0], 0.25),
    }
}

/// `spentAmmo`: whether the weapon has a shot, for which it may first take a piece of ammunition from the inventory.
fn spend(loaded: &mut Loaded, items: &mut [Option<ItemStack>], creative: bool, (worth, price): (&Table<i32>, i32)) -> bool {
    let found = items.iter_mut().filter(|_| loaded.ammo < price).find_map(|held| {
        let worth = *worth.get(item_name(held.as_ref().filter(|stack| !stack.is_empty())?.item))?;
        Some((held, worth))
    });
    if let Some((held, worth)) = found
        && let Some(stack) = held
    {
        loaded.ammo_stack = Some(stack.copy_with_count(1));
        if !creative {
            loaded.ammo = loaded.ammo.wrapping_add(worth);
            stack.count -= 1;
            held.take_if(|stack| stack.is_empty());
        }
    }
    if creative {
        return true;
    }
    if loaded.ammo <= 0 {
        return false;
    }
    loaded.ammo -= price;
    true
}

/// `Weapon.fire`, up to the shot itself.
pub fn fire(entity: &mut Entity, gun: Gun, creative: bool, direction: [f32; 3]) -> Fired {
    let mount = mount_of(entity, gun);
    let aircraft = own_mut(entity);
    let (weapon, stack, loaded) = match gun {
        Gun::Turret => (Weapon::HeavyCrossbow, Weapon::HeavyCrossbow.stack(), &mut aircraft.turret_weapon),
        Gun::Mounted { armed, index } => {
            let armed = &mut aircraft.weapons[armed];
            (armed.weapon, armed.stack.clone(), &mut armed.guns[index].1)
        }
    };
    let config = config();
    let ammunition = match weapon {
        Weapon::RotaryCannon => (&config.gunpowder_ammunition, 10),
        Weapon::HeavyCrossbow => (&config.arrow_ammunition, 50),
        Weapon::BombBay => (&config.bomb_bay_ammunition, 20),
        Weapon::Telescope => return Fired::Nothing,
    };
    if !spend(loaded, &mut aircraft.cargo.items, creative, ammunition) {
        return Fired::OutOfAmmo;
    }
    let ammo = loaded.ammo_stack.clone();
    let (offset, length) = barrel(weapon);
    let muzzle = transform(entity).transform(mount.transform(offset));
    let position = [0, 1, 2].map(|axis| muzzle[axis] + direction[axis] * length);
    let velocity = if gun == Gun::Turret { TURRET_VELOCITY } else { config.heavy_crossbow_velocity };
    Fired::Shot(Box::new(Shot { weapon, stack, ammo, position, speed: speed(entity), velocity }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(name: &str, count: i32) -> Option<ItemStack> {
        let item = calcite_data::registry("minecraft:item")?.id_of(name)? as u32;
        Some(ItemStack::new(item, count, calcite_items::Patch::default()))
    }

    #[test]
    fn a_weapon_takes_ammunition_only_when_it_runs_short() {
        let worth = Table(vec![("minecraft:arrow".to_owned(), 100)]);
        let mut items = [None, stack("minecraft:stone", 4), stack("minecraft:arrow", 2)];
        let mut loaded = Loaded::default();
        let fired: Vec<bool> = (0..5).map(|_| spend(&mut loaded, &mut items, false, (&worth, 50))).collect();
        assert_eq!(fired, [true, true, true, true, false]);
        assert!(items[2].is_none() && items[1].is_some());
    }

    #[test]
    fn a_creative_gunner_spends_nothing() {
        let worth = Table(vec![("minecraft:arrow".to_owned(), 100)]);
        let mut items = [stack("minecraft:arrow", 1)];
        let mut loaded = Loaded::default();
        assert!(spend(&mut loaded, &mut items, true, (&worth, 50)) && spend(&mut loaded, &mut [], true, (&worth, 50)));
        assert_eq!((loaded.ammo, items[0].as_ref().map(|stack| stack.count)), (0, Some(1)));
        assert!(loaded.ammo_stack.is_some());
    }
}
