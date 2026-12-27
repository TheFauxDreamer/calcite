//! `Mimic`: a dungeon's chest that isn't one.

use calcite_ai::{FloatGoal, HurtByTargetGoal, MeleeAttackGoal, MoveTowardsRestrictionGoal, NearestAttackableTargetGoal, Prey, RandomStrollGoal};
use calcite_protocol::play::{self, BlockParticles};

use super::super::{MobState, mob_mut};
use super::AetherEffect;
use super::moa::ContinuousMelee;
use crate::game::Game;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::play::DamageSource;
use crate::game::sounds::HOSTILE;

pub const MIMIC: &str = "aether:mimic";
/// The event of the smoke it appears in, in the place of a spawned mob's usual.
pub const SPAWN_EVENT: u8 = 70;
const CLASS: &str = "Mimic";
const KILL: &str = "aether:entity.mimic.kill";
const ATTACK: &str = "aether:entity.mimic.attack";
const SPLINTERS: usize = 20;
const SPLINTER_HEIGHT: f64 = 1.5;
const SPLINTER_SPREAD: f64 = 4.0;
const SPLINTER_SPEED: f32 = 0.05;
const BLOCK_PARTICLE: &str = "minecraft:block";
const CHEST: &str = "minecraft:chest";

pub fn constructed(mob: &mut MobState) {
    let goals = &mut mob.selectors.goals;
    goals.add_goal(0, Box::new(FloatGoal::new()));
    goals.add_goal(2, Box::new(ContinuousMelee { melee: MeleeAttackGoal::new(1.0, false), speed: 1.0 }));
    goals.add_goal(5, Box::new(MoveTowardsRestrictionGoal::new(1.0)));
    goals.add_goal(7, Box::new(RandomStrollGoal::water_avoiding(1.0)));
    let targets = &mut mob.selectors.targets;
    targets.add_goal(1, Box::new(HurtByTargetGoal::new().ignoring_damage_from(&[CLASS])));
    targets.add_goal(2, Box::new(NearestAttackableTargetGoal::new(Prey::Players, true)));
    mob.navigation.path.set_can_float(true);
}

/// `hurtServer`'s own part before a mob's: splinters fly, and it turns on whoever struck it. Whether it can be hurt.
pub fn before_hurt(entity: &mut Entity, source: &DamageSource, effects: &mut Vec<Effect>) -> bool {
    let Some(direct) = &source.direct else {
        return true;
    };
    if direct.kind == entity.kind {
        return false;
    }
    if !direct.living || mob_mut(&mut entity.behavior).living.hurt_time != 0 {
        return true;
    }
    let size = entity.size();
    let [x, y, z] = entity.body.position;
    let position = [x, y + f64::from(size.height) / SPLINTER_HEIGHT, z];
    let [across, up] = [size.width, size.height].map(|span| (f64::from(span) / SPLINTER_SPREAD) as f32);
    let chest = calcite_data::Block::from_name(CHEST).expect("vanilla has chests").default_state();
    let particle = calcite_data::particle_id(BLOCK_PARTICLE);
    for _ in 0..SPLINTERS {
        let splinter = BlockParticles { particle, state: chest.id() as i32, block: None, position, spread: [across, up, across], speed: SPLINTER_SPEED, count: 1 };
        effects.push(Effect::Nearby(play::block_particles(&splinter), position));
    }
    if !(direct.player && direct.creative) {
        mob_mut(&mut entity.behavior).target = Some(direct.entity_id);
    }
    true
}

impl Game {
    /// `doHurtTarget` after a mob's own: one sound for a bite, another for the last.
    pub(in crate::game) fn mimic_bit(&mut self, level: usize, id: i32, target: i32) {
        let alive = match self.entities[level].player_connection(target).and_then(|connection| self.player(connection)) {
            Some(player) => player.health() > 0.0,
            None => self.entities[level].get(target).is_some_and(super::super::alive),
        };
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        let pitch = super::voice_pitch(entity);
        if let Some(sound) = super::entity_sound(entity, if alive { ATTACK } else { KILL }, 1.0, pitch) {
            self.play_footstep(level, &sound, HOSTILE, None);
        }
    }
}

/// What follows a bite.
pub fn bit(target: i32) -> Effect {
    Effect::Aether(Box::new(AetherEffect::MimicBit(target)))
}
