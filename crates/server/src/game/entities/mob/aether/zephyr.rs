//! `Zephyr`: a living cloud that drifts about and blows snowballs at players it sees.

use calcite_ai::{CombatView, Flag, Flags, GhastLookGoal, Goal, MobView, MoveStyle, NearestAttackableTargetGoal, Operation, Prey, view_vector};
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use super::super::MobState;
use super::super::nether::Fireball;
use super::super::view::MobCtx;
use super::{Aether, own_sound};
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::world::World;

pub const ZEPHYR: &str = "aether:zephyr";
pub const VOLUME: f32 = 3.0;
const SNOWBALL: &str = "aether:zephyr_snowball";
const AMBIENT: &str = "aether:entity.zephyr.ambient";
const SHOOT: &str = "aether:entity.zephyr.shoot";
const CHARGE_TIME: u8 = 16;
const TARGET_INTERVAL: i32 = 10;
const WANDER: f32 = 16.0;
const NEAR_SQR: f64 = 1.0;
const FAR_SQR: f64 = 3600.0;
const PUSH: f64 = 0.1;
const NEAR: f64 = 1.0e-5_f32 as f64;
const FLOAT_SPREAD: i32 = 5;
const MIN_FLOAT: i32 = 2;
const RANGE_SQR: f64 = 1600.0;
const WARN_TIME: i32 = 10;
const SHOOT_TIME: i32 = 20;
const RELOAD_TIME: i32 = -40;
const PITCH_SPREAD: f32 = 0.2;
const MUZZLE: f64 = 4.0;
const LIFT: f64 = 0.5;
const BELOW_WORLD: f64 = 2.0;
const ABOVE_WORLD: f64 = 1.0;

#[derive(Default)]
pub struct Zephyr {
    float_duration: i32,
}

pub fn constructed(mob: &mut MobState) {
    mob.controls.movement.style = MoveStyle::Blank;
    let goals = &mut mob.selectors.goals;
    goals.add_goal(5, Box::new(FloatAround));
    goals.add_goal(7, Box::new(Look(GhastLookGoal)));
    goals.add_goal(7, Box::new(ShootSnowball));
    mob.selectors.targets.add_goal(1, Box::new(NearestAttackableTargetGoal::with(Prey::Players, TARGET_INTERVAL, true, None)));
}

/// `aiStep`'s own part: a zephyr that leaves the world is gone.
pub fn ai_step_end(entity: &Entity, (world, level): (&World, usize), effects: &mut Vec<Effect>) {
    let level = &world.levels[level];
    let y = entity.body.position[1];
    if y < f64::from(level.lowest_land()) - BELOW_WORLD || y > f64::from(level.max_y()) + ABOVE_WORLD {
        effects.push(Effect::Discard);
    }
}

/// `RandomFloatAroundGoal`.
struct FloatAround;

impl<'a> Goal<MobCtx<'a>> for FloatAround {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move])
    }

    fn trace_name(&self) -> &'static str {
        "RandomFloatAroundGoal"
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        let movement = &mob.controls.movement;
        let (wanted, position) = (movement.wanted(), mob.me.body.position);
        let gap: f64 = [0, 1, 2].map(|axis| wanted[axis] - position[axis]).iter().map(|gap| gap * gap).sum();
        !movement.has_wanted() || !(NEAR_SQR..=FAR_SQR).contains(&gap)
    }

    fn can_continue_to_use(&mut self, _: &mut MobCtx<'a>) -> bool {
        false
    }

    fn start(&mut self, mob: &mut MobCtx<'a>) {
        let wanted = mob.me.body.position.map(|axis| axis + f64::from((mob.random.next_float() * 2.0 - 1.0) * WANDER));
        mob.controls.movement.set_wanted_position(wanted, 1.0);
    }
}

/// `ZephyrLookGoal`: a ghast's, but not every tick.
struct Look(GhastLookGoal);

impl<'a> Goal<MobCtx<'a>> for Look {
    fn flags(&self) -> Flags {
        Goal::<MobCtx<'a>>::flags(&self.0)
    }

    fn trace_name(&self) -> &'static str {
        "ZephyrLookGoal"
    }

    fn can_use(&mut self, _: &mut MobCtx<'a>) -> bool {
        true
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>) {
        self.0.tick(mob);
    }
}

fn set_charge(mob: &mut MobCtx<'_>, time: i32) {
    mob.synched.push((CHARGE_TIME, EntityValue::Int(time)));
}

/// `ZephyrShootSnowballGoal`.
struct ShootSnowball;

impl<'a> Goal<MobCtx<'a>> for ShootSnowball {
    fn flags(&self) -> Flags {
        Flags::of(&[])
    }

    fn trace_name(&self) -> &'static str {
        "ZephyrShootSnowballGoal"
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        mob.target().is_some()
    }

    fn start(&mut self, mob: &mut MobCtx<'a>) {
        set_charge(mob, 0);
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>) {
        set_charge(mob, 0);
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>) {
        let Some(target) = mob.target().and_then(|id| mob.glimpse(id)) else {
            return;
        };
        let charge = mob.pending_int(CHARGE_TIME);
        if mob.distance_to_sqr(target.position) >= RANGE_SQR || !mob.has_line_of_sight(&target) {
            if charge > 0 {
                set_charge(mob, charge - 1);
            }
            return;
        }
        match charge + 1 {
            WARN_TIME => {
                set_charge(mob, WARN_TIME);
                let pitch = pitch(mob);
                own_sound(mob, AMBIENT, VOLUME, pitch);
            }
            SHOOT_TIME => {
                let look = view_vector(mob.me.body.rotation[1], mob.me.body.head);
                let [x, y, z] = mob.me.body.position;
                let middle = y + f64::from(mob.me.size.height) * 0.5;
                let muzzle = [x + look[0] * MUZZLE, middle + LIFT, z + look[2] * MUZZLE];
                let aim = [target.position[0], target.position[1] + f64::from(target.size[1]) * 0.5, target.position[2]];
                let pitch = pitch(mob);
                own_sound(mob, SHOOT, VOLUME, pitch);
                let snowball = Fireball::new(SNOWBALL, muzzle, [0, 1, 2].map(|axis| aim[axis] - muzzle[axis]), mob.me.body.rotation);
                mob.effects.extend(snowball.map(|snowball| Effect::Fireball(Box::new(snowball))));
                set_charge(mob, RELOAD_TIME);
            }
            charged => set_charge(mob, charged),
        }
    }
}

fn pitch(mob: &mut MobCtx<'_>) -> f32 {
    (mob.level_random.next_float() - mob.level_random.next_float()) * PITCH_SPREAD + 1.0
}

/// `ZephyrMoveControl.tick`: now and then a push towards where it means to go, if nothing is in the way.
pub fn steer(mob: &mut MobCtx<'_>) {
    let Some(Aether::Zephyr(zephyr)) = mob.aether.as_deref_mut() else {
        return;
    };
    if mob.controls.movement.operation() != Operation::MoveTo {
        return;
    }
    let due = zephyr.float_duration <= 0;
    zephyr.float_duration -= 1;
    if !due {
        return;
    }
    zephyr.float_duration += mob.random.next_int_bounded(FLOAT_SPREAD) + MIN_FLOAT;
    let (wanted, position) = (mob.controls.movement.wanted(), mob.me.body.position);
    let way = [0, 1, 2].map(|axis| wanted[axis] - position[axis]);
    let length = way.iter().map(|axis| axis * axis).sum::<f64>().sqrt();
    let step = if length < NEAR { [0.0; 3] } else { way.map(|axis| axis / length) };
    if can_reach(mob, step, length.ceil() as i32) {
        for (axis, step) in step.into_iter().enumerate() {
            mob.me.body.delta[axis] += step * PUSH;
        }
    } else {
        mob.controls.movement.set_wait();
    }
}

fn can_reach(mob: &MobCtx<'_>, step: [f64; 3], distance: i32) -> bool {
    let mut shift = [0.0; 3];
    (1..distance).all(|_| {
        shift = [0, 1, 2].map(|axis| shift[axis] + step[axis]);
        mob.no_collision_moved(shift)
    })
}
