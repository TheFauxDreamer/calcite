//! `Cockatrice`: a flightless bird of the dark, which glides down and shoots poison needles.

use calcite_ai::{FloatGoal, Glimpse, HurtByTargetGoal, LookAtPlayerGoal, NearestAttackableTargetGoal, Prey, RandomLookAroundGoal, RandomStrollGoal, RangedAttackGoal};
use calcite_pathfinding::NavigationKind;
use calcite_protocol::play::EntityValue;

use super::super::MobState;
use super::super::navigation::Navigation;
use super::super::view::MobCtx;
use super::{Aether, Needle, own_sound, shoot_needle};
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;

pub const COCKATRICE: &str = "aether:cockatrice";
pub const FALL_DISTANCE: i32 = 14;
const SHOOT: &str = "aether:entity.cockatrice.shoot";
const FLAP: &str = "aether:entity.cockatrice.flap";
const ON_GROUND: u8 = 16;
const ATTACK_INTERVAL: i32 = 60;
const ATTACK_RADIUS: f32 = 10.0;
const LOOK_DISTANCE: f32 = 5.0;
const FALL_OF_GRAVITY: f64 = -1.25;
const FALL_SPEED: f64 = -0.1;
const AIM: f64 = 0.75;
const LIFT_PER_DISTANCE: f64 = 0.2;
const UNCERTAINTY: i32 = 14;
const STEADIER: i32 = 4;
const VOLUME: f32 = 2.0;

#[derive(Default)]
pub struct Cockatrice {
    flap_cooldown: i32,
}

pub fn constructed(mob: &mut MobState) {
    mob.navigation = Navigation::of(NavigationKind::Fall, &mob.living);
    mob.navigation.path.set_can_float(true);
    let goals = &mut mob.selectors.goals;
    goals.add_goal(0, Box::new(FloatGoal::new()));
    goals.add_goal(2, Box::new(RangedAttackGoal::new(1.0, ATTACK_INTERVAL, ATTACK_RADIUS)));
    goals.add_goal(3, Box::new(RandomStrollGoal::falling(1.0)));
    goals.add_goal(6, Box::new(LookAtPlayerGoal::new(LOOK_DISTANCE)));
    goals.add_goal(6, Box::new(RandomLookAroundGoal::default()));
    let targets = &mut mob.selectors.targets;
    targets.add_goal(1, Box::new(HurtByTargetGoal::new()));
    targets.add_goal(2, Box::new(NearestAttackableTargetGoal::new(Prey::Players, true)));
}

fn set_on_ground(data: &mut SynchedData, on_ground: bool) {
    data.set(ON_GROUND, EntityValue::Bool(on_ground));
}

pub fn tick_end(entity: &mut Entity, effects: &mut Vec<Effect>) {
    if entity.body.on_ground {
        set_on_ground(&mut entity.data, true);
    }
    let fall_speed = super::fall_speed(entity, FALL_OF_GRAVITY, FALL_SPEED);
    if entity.body.delta[1] < fall_speed {
        entity.body.delta[1] = fall_speed;
        entity.body.needs_sync = true;
        set_on_ground(&mut entity.data, false);
    }
    let aloft = !entity.body.on_ground;
    super::flap(entity, (FLAP, aloft), effects, |aether| match aether {
        Aether::Cockatrice(cockatrice) => Some(&mut cockatrice.flap_cooldown),
        _ => None,
    });
}

/// `jumpFromGround`'s own part.
pub fn jumped(data: &mut SynchedData) {
    set_on_ground(data, false);
}

pub fn shoot(mob: &mut MobCtx<'_>, target: &Glimpse) {
    let position = mob.me.body.position;
    let from = super::needle_start(mob);
    let (x, z) = (target.position[0] - position[0], target.position[2] - position[2]);
    let y = target.position[1] + f64::from(target.size[1]) * AIM - from[1];
    let distance = f64::from(((x * x + z * z) as f32).sqrt());
    let uncertainty = (UNCERTAINTY - i32::from(mob.me.world.difficulty) * STEADIER) as f32;
    let needle = Needle { from, direction: [x, y + distance * LIFT_PER_DISTANCE, z], power: 1.0, uncertainty };
    let pitch = super::shot_pitch(mob);
    own_sound(mob, SHOOT, VOLUME, pitch);
    shoot_needle(mob, needle);
}
