//! Friends & Foes' `IllusionerOnEntitySpawn` (`OnEntitySpawn`), which its `SpawnHelperMixin`,
//! `StructureTemplateEntitySpawnMixin` and `PatrolSpawnerMixin` fire: where the config has F&F's illusioner replace
//! vanilla's, a vanilla illusioner spawning naturally, at chunk generation or from a structure template becomes F&F's.
//! Neither vanilla's data nor F&F's spawns vanilla illusioners those ways, so this matters only to datapacks that do.
//! (Patrols are always pillagers before F&F's own swap, so a patrol never meets one.)

use calcite_items::EquipmentSlot;
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use crate::game::entities::data::{CUSTOM_NAME, CUSTOM_NAME_VISIBLE};
use crate::game::entities::entity::{Behavior, Entity};

const VANILLA_ILLUSIONER: &str = "minecraft:illusioner";
const ILLUSIONER: &str = "friendsandfoes:illusioner";

/// Whether F&F would take this spawn for its own illusioner.
pub fn replaces(kind: usize) -> bool {
    if !crate::modded::friendsandfoes::present() || calcite_data::entity_type_id(VANILLA_ILLUSIONER) != Some(kind) {
        return false;
    }
    let config = crate::modded::friendsandfoes::config::config();
    config.enable_illusioner && config.replace_vanilla_illusioner
}

/// `handleOnEntitySpawn`'s new illusioner, before its `finalizeSpawn`: made where the vanilla one is (its own random
/// draws a facing that `copyPosition` then replaces), facing as it does, with its age, AI, invulnerability, name,
/// persistence and loot pickup, and its gear, taken from it with the drop chances.
pub fn replacement(original: &mut Entity, id: i32) -> Option<Entity> {
    let kind = calcite_data::entity_type_id(ILLUSIONER)?;
    let mut swap = crate::game::entities::create_entity(kind, id)?;
    let facing = swap.random.next_float() * 360.0;
    swap.body.snap_to(original.body.position, [facing, 0.0]);
    swap.body.snap_to(original.body.position, original.body.rotation);
    swap.body.head = original.body.head;
    swap.invulnerable = original.invulnerable;
    if !matches!(original.data.get(CUSTOM_NAME), EntityValue::Name(None)) {
        for slot in [CUSTOM_NAME, CUSTOM_NAME_VISIBLE] {
            swap.data.set(slot, original.data.get(slot).clone());
        }
    }
    let no_ai = super::super::no_ai(&original.data);
    super::super::set_no_ai(&mut swap.data, no_ai);
    let (Behavior::Mob(from), Behavior::Mob(to)) = (&mut original.behavior, &mut swap.behavior) else {
        return Some(swap);
    };
    to.living.y_body_rot = from.living.y_body_rot;
    to.living.y_body_rot_o = from.living.y_body_rot_o;
    to.living.y_head_rot_o = from.living.y_head_rot_o;
    to.persistence_required |= from.persistence_required;
    to.can_pick_up_loot = from.can_pick_up_loot;
    for slot in EquipmentSlot::VALUES {
        if let Some(stack) = from.equipment.set(slot, None).filter(|stack| !stack.is_empty()) {
            to.equipment.set(slot, Some(stack));
            to.equipment.set_drop_chance(slot, from.equipment.drop_chance(slot));
        }
    }
    Some(swap)
}
