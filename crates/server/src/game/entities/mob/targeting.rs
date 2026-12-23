use std::sync::LazyLock;

use calcite_ai::brain::EntityRef;
use calcite_ai::brain::keys::ATTACK_TARGET;

use super::state;
use crate::game::entities::entity::Entity;

const BRAIN_TARGETERS: [&str; 9] = [
    "minecraft:piglin",
    "minecraft:piglin_brute",
    "minecraft:hoglin",
    "minecraft:zoglin",
    "minecraft:axolotl",
    "minecraft:frog",
    "minecraft:warden",
    "minecraft:breeze",
    "minecraft:creaking",
];

static BRAIN_TARGETER_KINDS: LazyLock<Vec<usize>> = LazyLock::new(|| {
    let types = calcite_data::entity_types();
    BRAIN_TARGETERS.iter().map(|name| types.iter().position(|kind| kind.name == *name).expect("a vanilla entity type")).collect()
});

pub fn targets_from_brain(kind: usize) -> bool {
    BRAIN_TARGETER_KINDS.contains(&kind) || super::friendsandfoes::targets_from_brain(kind)
}

pub fn get_target(entity: &Entity) -> Option<i32> {
    let mob = state(entity)?;
    if !targets_from_brain(entity.kind) {
        return mob.target;
    }
    mob.thinker.as_deref().and_then(|thinker| thinker.mind.memories.get_copy(ATTACK_TARGET)).map(|EntityRef(id)| id)
}
