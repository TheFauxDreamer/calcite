//! The Aether's entities that are not mobs, and what its content does to entities.

mod events;
pub mod floating;
mod loot;
pub mod parachute;
mod weapons;

use super::entity::{Behavior, Entity};
use super::tick::Effect;
use crate::game::play::body::Place;

/// One of The Aether's entities that is no mob, behind one arm of `Behavior`.
pub enum AetherEntity {
    Parachute(parachute::Parachute),
}

impl AetherEntity {
    pub fn pickable(&self) -> bool {
        match self {
            AetherEntity::Parachute(_) => true,
        }
    }

    pub fn attackable(&self) -> bool {
        match self {
            AetherEntity::Parachute(_) => false,
        }
    }
}

pub fn tick(entity: &mut Entity, place: &Place, effects: &mut Vec<Effect>) {
    let Behavior::Aether(aether) = &entity.behavior else {
        return;
    };
    match &**aether {
        AetherEntity::Parachute(parachute) => {
            let rider = parachute.rider();
            parachute::tick(entity, rider, place, effects);
        }
    }
}
