//! `AechorPlant`: a flower rooted to its spot, which shoots poison needles at players nearby.

use calcite_ai::{Glimpse, HurtByTargetGoal, NearestAttackableTargetGoal, Prey, RangedAttackGoal};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use super::super::hurt::Place;
use super::super::interact::{Held, Interacted, Interactor, Swing, held_is, stack_of};
use super::super::view::MobCtx;
use super::super::{MobState, mob_mut};
use super::{Needle, own_sound, shoot_needle};
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::play::DamageSource;
use crate::physics::Dimensions;

pub const AECHOR_PLANT: &str = "aether:aechor_plant";
const SHOOT: &str = "aether:entity.aechor_plant.shoot";
const GROUND: &str = "aether:aechor_plant_spawnable_on";
const BUCKET: &str = "aether:skyroot_bucket";
const POISON_BUCKET: &str = "aether:skyroot_poison_bucket";
const SIZE: u8 = 16;
const POISON_REMAINING: u8 = 17;
const TARGETING: u8 = 18;
const POISON: i32 = 2;
const SIZES: i32 = 4;
const ATTACK_INTERVAL: i32 = 60;
const ATTACK_RADIUS: f32 = 10.0;
const SIGHT: f64 = 8.0;
const HURT_DRAWS: usize = 80;
const VOLUME: f32 = 2.0;

pub fn constructed(mob: &mut MobState) {
    mob.selectors.goals.add_goal(0, Box::new(RangedAttackGoal::new(1.0, ATTACK_INTERVAL, ATTACK_RADIUS)));
    let targets = &mut mob.selectors.targets;
    targets.add_goal(1, Box::new(HurtByTargetGoal::new()));
    targets.add_goal(2, Box::new(NearestAttackableTargetGoal::new(Prey::Players, true)));
}

pub fn constructed_data(data: &mut SynchedData) {
    data.set(POISON_REMAINING, EntityValue::Int(POISON));
}

/// `finalizeSpawn`, which leaves a mob's own out: it takes root in the middle of its block.
pub fn finalize_spawn(entity: &mut Entity) {
    let size = entity.random.next_int_bounded(SIZES) + 1;
    entity.data.set(SIZE, EntityValue::Int(size));
    let [x, y, z] = entity.body.block_position().map(f64::from);
    entity.body.set_position([x + 0.5, y, z + 0.5]);
}

/// Its size, which no scale changes.
pub fn dimensions(data: &SynchedData) -> Dimensions {
    let size = data.int(SIZE) as f32;
    let height = 0.5 + size * 0.075;
    Dimensions { width: 0.75 + size * 0.125, height, eye_height: height / 1.15 }
}

pub fn tick_end(entity: &mut Entity, place: &Place, targeting: bool, effects: &mut Vec<Effect>) {
    let [x, y, z] = entity.body.block_position();
    if !place.world.block_state(place.level, [x, y - 1, z]).is_in_tag(GROUND) && entity.vehicle.is_none() {
        let source = DamageSource::of(calcite_data::damage_type_ids::GENERIC_KILL.get());
        super::super::hurt::hurt(entity, &source, f32::MAX, place, effects);
    }
    if targeting != entity.data.boolean(TARGETING) {
        entity.data.set(TARGETING, EntityValue::Bool(targeting));
    }
}

pub fn interact(entity: &mut Entity, player: &Interactor) -> Option<Interacted> {
    let poison = entity.data.int(POISON_REMAINING);
    if poison <= 0 || !held_is(player.held, BUCKET) {
        return None;
    }
    entity.data.set(POISON_REMAINING, EntityValue::Int(poison - 1));
    Some(Interacted { swing: Some(Swing::Predicted), held: Held::Filled { result: stack_of(POISON_BUCKET), limit_creative: true }, effects: Vec::new() })
}

/// `hurtServer`'s own part before a mob's: the sparks its client would show.
pub fn before_hurt(entity: &mut Entity) {
    if mob_mut(&mut entity.behavior).living.hurt_time == 0 {
        for _ in 0..HURT_DRAWS {
            entity.random.next_float();
        }
    }
}

/// `hasLineOfSight`'s own part: it sees no further than eight blocks.
pub fn within_sight(mob: &MobCtx<'_>, target: &Glimpse) -> bool {
    let gap = [0, 1, 2].map(|axis| mob.me.body.position[axis] - target.position[axis]);
    f64::from(((gap[0] * gap[0] + gap[1] * gap[1] + gap[2] * gap[2]) as f32).sqrt()) <= SIGHT
}

pub fn shoot(mob: &mut MobCtx<'_>, target: &Glimpse) {
    let position = mob.me.body.position;
    let (x, z) = (target.position[0] - position[0], target.position[2] - position[2]);
    let sqrt = (x * x + z * z + 0.1).sqrt();
    let y = 0.1 + sqrt * 0.5 + (position[1] - target.position[1]) * 0.25;
    let distance = 1.5 / sqrt;
    let needle = Needle { from: super::needle_start(mob), direction: [x * distance, y + 0.5, z * distance], power: 0.285 + y as f32 * 0.08, uncertainty: 1.0 };
    let pitch = super::shot_pitch(mob);
    own_sound(mob, SHOOT, VOLUME, pitch);
    shoot_needle(mob, needle);
}

pub fn save(data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
    put("Size", Tag::Int(data.int(SIZE)));
    put("Poison Remaining", Tag::Int(data.int(POISON_REMAINING)));
}

pub fn load(tag: &Compound, data: &mut SynchedData) {
    for (key, slot) in [("Size", SIZE), ("Poison Remaining", POISON_REMAINING)] {
        if tag.get(key).is_some() {
            data.set(slot, EntityValue::Int(tag.int(key).unwrap_or(0)));
        }
    }
}
