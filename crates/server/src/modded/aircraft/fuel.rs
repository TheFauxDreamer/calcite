//! What burns in an aircraft's boiler, and for how long: `Utils.getFuelTime` and the Fabric fuel registry.

use calcite_data::{BucketKind, FluidType, bucket, empty_bucket, registry, tagged};
use calcite_items::{ItemStack, Patch};

use super::config::config;
use super::item_name;
use crate::world::Level;
use crate::world::fuel::set_burn_time;

const FLUIDS: &str = "minecraft:fluid";

/// `getItemFuelTime`. `vanilla` says how long vanilla's fuels burn.
fn item_time(vanilla: &mut impl FnMut(&ItemStack) -> i32, stack: &ItemStack) -> i32 {
    if stack.is_empty() {
        return 0;
    }
    if let Some(time) = config().fuel_list.get(item_name(stack.item)) {
        return *time;
    }
    if config().accept_vanilla_fuel { vanilla(stack).max(0) } else { 0 }
}

/// `getFluidFuelTime`, by the fluid's own setting, then its tags', then its bucket's.
fn fluid_time(vanilla: &mut impl FnMut(&ItemStack) -> i32, fluid: FluidType) -> i32 {
    let fuels = &config().fluid_fuel_list;
    let name = registry(FLUIDS).and_then(|fluids| fluids.name_of(fluid.id() as usize)).unwrap_or_default();
    if let Some(time) = fuels.get(name) {
        return *time;
    }
    let tag = fuels.0.iter().find(|(key, _)| key.strip_prefix('#').is_some_and(|tag| tagged(FLUIDS, tag, u32::from(fluid.id()))));
    match tag {
        Some((_, time)) => *time,
        None => item_time(vanilla, &ItemStack::new(fluid.bucket(), 1, Patch::default())),
    }
}

/// How long the fluid in a full bucket burns. Fabric counts no bucket with a creature in it.
fn bucket_time(vanilla: &mut impl FnMut(&ItemStack) -> i32, stack: &ItemStack) -> i32 {
    match bucket(stack.item).filter(|bucket| bucket.kind == BucketKind::Plain) {
        Some(bucket) if !stack.is_empty() => fluid_time(vanilla, bucket.fluid).max(0),
        _ => 0,
    }
}

/// Whether a stack belongs in a boiler: whether `getFuelTime` is more than nothing.
pub fn burns(stack: &ItemStack) -> bool {
    item_time(&mut set_burn_time, stack) > 0 || bucket_time(&mut set_burn_time, stack) > 0
}

/// Burns one item, or one bucket, off a boiler's slot.
pub fn burn(overworld: &mut Level, slot: &mut Option<ItemStack>) -> i32 {
    let Some(stack) = slot.as_mut().filter(|stack| !stack.is_empty()) else {
        return 0;
    };
    let mut vanilla = |stack: &ItemStack| overworld.burn_time(stack);
    let time = item_time(&mut vanilla, stack);
    if time > 0 {
        let left = calcite_data::crafting_remainder(stack.item);
        stack.count -= 1;
        if stack.count <= 0 {
            *slot = left.map(|(item, count)| ItemStack::new(item, count, Patch::default()));
        }
        return time;
    }
    let time = bucket_time(&mut vanilla, stack);
    if time > 0 && stack.count == 1 {
        *slot = Some(ItemStack::new(empty_bucket(), 1, Patch::default()));
        return time;
    }
    0
}
