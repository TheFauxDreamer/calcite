//! The goals of Better End's end slime (`EndSlimeEntity`): a slime's, but for how often they think, and that it doesn't
//! hop where it would fall.

use calcite_java::mth;
use calcite_random::RandomSource;

use super::cube::{CubeView, look_at_target, set_direction};
use super::end_fliers::{AirView, down_ray};
use crate::controls::Controlled;
use crate::flags::{Flag, Flags};
use crate::selector::Goal;

const JUMP_CHANCE: f32 = 0.8;
const SWIM_SPEED: f64 = 1.2;
const HOP_SPEED: f64 = 1.0;
const FACING_TICKS: i32 = 300;
const LOOK_MIN: i32 = 40;
const LOOK_SPREAD: i32 = 60;
const FULL_TURN: i32 = 360;
const DEGREES: f32 = std::f32::consts::PI / 180.0;
/// How fast the slime has to be to look where it lands, how far ahead that is, and how deep it may drop.
const FAST: f64 = 0.1;
const AHEAD: f32 = 4.0;
const DEPTH_SEEN: i32 = 16;
const DEPTH_FEARED: i32 = 5;

pub struct EndSlimeSwimmingGoal;

impl<C: CubeView> Goal<C> for EndSlimeSwimmingGoal {
    fn debug_name(&self) -> &'static str {
        "SwimmingGoal"
    }

    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Jump, Flag::Move])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        mob.in_water() || mob.in_lava()
    }

    fn tick(&mut self, mob: &mut C) {
        if mob.random().next_float() < JUMP_CHANCE {
            mob.controls().jump.jump();
        }
        mob.controls().movement.set_wanted_movement(SWIM_SPEED);
    }
}

#[derive(Default)]
pub struct EndSlimeFaceTowardTargetGoal {
    ticks_left: i32,
}

impl EndSlimeFaceTowardTargetGoal {
    fn faces<C: CubeView>(mob: &C) -> bool {
        let target = mob.target().and_then(|id| mob.combatant(id));
        target.is_some_and(|target| target.glimpse.alive && !(target.player && mob.players().iter().any(|player| player.glimpse.id == target.glimpse.id && player.invulnerable)))
    }
}

impl<C: CubeView> Goal<C> for EndSlimeFaceTowardTargetGoal {
    fn debug_name(&self) -> &'static str {
        "FaceTowardTargetGoal"
    }

    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Look])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        EndSlimeFaceTowardTargetGoal::faces(mob)
    }

    fn start(&mut self, _mob: &mut C) {
        self.ticks_left = FACING_TICKS;
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        if !EndSlimeFaceTowardTargetGoal::faces(mob) {
            return false;
        }
        self.ticks_left -= 1;
        self.ticks_left > 0
    }

    fn tick(&mut self, mob: &mut C) {
        if let Some(target) = mob.target().and_then(|id| mob.glimpse(id)) {
            look_at_target(mob, &target);
        }
        let y_rot = mob.body().y_rot();
        let often = mob.cube_deals_damage();
        set_direction(mob, y_rot, often);
    }
}

#[derive(Default)]
pub struct EndSlimeRandomLookGoal {
    target_yaw: f32,
    timer: i32,
}

impl<C: CubeView> Goal<C> for EndSlimeRandomLookGoal {
    fn debug_name(&self) -> &'static str {
        "RandomLookGoal"
    }

    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Look])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        mob.target().is_none() && (mob.body().on_ground() || mob.in_water() || mob.in_lava() || mob.levitating())
    }

    fn tick(&mut self, mob: &mut C) {
        self.timer -= 1;
        if self.timer <= 0 {
            self.timer = LOOK_MIN + mob.random().next_int_bounded(LOOK_SPREAD);
            self.target_yaw = mob.random().next_int_bounded(FULL_TURN) as f32;
        }
        set_direction(mob, self.target_yaw, false);
    }
}

pub struct EndSlimeMoveGoal;

impl<C: CubeView + AirView> Goal<C> for EndSlimeMoveGoal {
    fn debug_name(&self) -> &'static str {
        "MoveGoal"
    }

    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Jump, Flag::Move])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        if mob.riding() {
            return false;
        }
        let body = mob.body();
        let (yaw, speed) = (body.y_head_rot(), body.speed());
        if f64::from(speed) <= FAST {
            return true;
        }
        let turn = f64::from(-yaw * DEGREES);
        let ahead = [mth::sin(turn), mth::cos(turn)].map(|axis| (axis * speed * AHEAD) as i32);
        let [x, y, z] = body.block_position();
        down_ray(mob, [x + ahead[0], y, z + ahead[1]], DEPTH_SEEN) < DEPTH_FEARED
    }

    fn tick(&mut self, mob: &mut C) {
        mob.controls().movement.set_wanted_movement(HOP_SPEED);
    }
}
