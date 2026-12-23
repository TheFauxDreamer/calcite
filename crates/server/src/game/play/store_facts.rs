use calcite_items::{ConsumeEffect, EquipmentSlot};
use calcite_loot::{EntityFacts, EntityParams, ResolvedText};

const HANDS: [EquipmentSlot; 2] = [EquipmentSlot::MainHand, EquipmentSlot::OffHand];

use super::PlayListener;
use super::pose::Pose;
use super::save::Attached;
use crate::game::Shared;
use super::body::Footstep;
use crate::game::entities::Dismounted;
use crate::physics::Aabb;

#[derive(Default)]
pub struct StoreFacts {
    pub attached: Attached,
    pub vehicle: Option<Box<EntityFacts>>,
    pub looking_at: Option<Box<EntityFacts>>,
    pub texts: Vec<ResolvedText>,
    pub hard_colliders: Vec<Aabb>,
    pub leaving: Option<Box<Leaving>>,
    /// Friends & Foes: the mobs after the player, should a totem of illusion save them.
    pub fnf_pursuers: Vec<i32>,
}

pub struct Leaving {
    pub vehicle: i32,
    pub vehicle_at: [f64; 3],
    pub effects: Vec<i32>,
    pub passengers: Vec<u8>,
    pub dismounted: Dismounted<Pose>,
    pub goggles: Option<Footstep>,
}

pub struct TeleportFacts {
    pub hard_colliders: Vec<Aabb>,
    pub leaving: Option<Box<Leaving>>,
    pub fnf_pursuers: Vec<i32>,
}

impl PlayListener {
    pub fn set_store_facts(&mut self, facts: StoreFacts) {
        self.store_facts = facts;
    }

    pub fn set_teleport_facts(&mut self, facts: TeleportFacts) -> TeleportFacts {
        let hard_colliders = std::mem::replace(&mut self.store_facts.hard_colliders, facts.hard_colliders);
        let leaving = std::mem::replace(&mut self.store_facts.leaving, facts.leaving);
        let fnf_pursuers = std::mem::replace(&mut self.store_facts.fnf_pursuers, facts.fnf_pursuers);
        TeleportFacts { hard_colliders, leaving, fnf_pursuers }
    }

    pub fn random_teleport_reach(&self) -> Option<f32> {
        let mut reach: Option<f32> = None;
        for slot in HANDS {
            let Some(stack) = self.inventory.item_by_slot(slot) else {
                continue;
            };
            let consumable = stack.consumable();
            let eaten = consumable.iter().flat_map(|consumable| consumable.consume_effects());
            for effect in stack.death_effects().into_iter().flatten().chain(eaten) {
                if let ConsumeEffect::TeleportRandomly { diameter, .. } = effect {
                    reach = Some(reach.map_or(diameter, |most| most.max(diameter)));
                }
            }
        }
        if self.holds_fnf_illusion_totem() {
            let diameter = super::fnf_player::ILLUSION_TELEPORT_DIAMETER;
            reach = Some(reach.map_or(diameter, |most| most.max(diameter)));
        }
        reach
    }

    pub(super) fn loot_user(&self, shared: &Shared) -> EntityParams {
        EntityParams { this: self.loot_facts(shared), texts: self.store_facts.texts.clone(), ..EntityParams::default() }
    }
}
