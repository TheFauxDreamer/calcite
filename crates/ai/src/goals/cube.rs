use calcite_random::RandomSource;

use super::archery::look_at_rotation;
use crate::combat::{CombatView, can_attack};
use crate::controls::{Controlled, Controls, CubeSteering, LookStyle, MoveStyle, Operation};
use crate::flags::{Flag, Flags};
use crate::mob::{Glimpse, MobView};
use crate::rotation::rotlerp;
use crate::selector::{Goal, adjusted_tick_delay, reduced_tick_delay};

const MAX_TURN: f32 = 90.0;
const JUMP_CHANCE: f32 = 0.8;
const FLOAT_SPEED: f64 = 1.2;
const HOP_SPEED: f64 = 1.0;
const TIRED_TICKS: i32 = 300;
const LOOK_SPEED: f32 = 10.0;
const AGGRESSIVE_DELAY_DIVISOR: i32 = 3;
const RANDOMIZE_MIN: i32 = 40;
const RANDOMIZE_SPREAD: i32 = 60;
const FULL_TURN: i32 = 360;

pub trait CubeView: CombatView {
    fn cube_jump_delay(&mut self) -> i32;

    fn play_cube_jump_sound(&mut self);

    fn cube_deals_damage(&self) -> bool;

    fn levitating(&self) -> bool;

    fn riding(&self) -> bool;

    fn swallowed(&self) -> bool;

    fn swallow_candidate(&mut self) -> Option<Glimpse>;
}

pub fn constructed_steering(y_rot: f32) -> MoveStyle {
    MoveStyle::Cube(CubeSteering { y_rot: calcite_java::mth::rad_to_deg_float_pi(y_rot), jump_delay: 0, aggressive: false })
}

fn steering<C: MobView>(mob: &mut C) -> Option<&mut CubeSteering> {
    match &mut mob.controls().movement.style {
        MoveStyle::Cube(steering) => Some(steering),
        _ => None,
    }
}

pub(crate) fn set_direction<C: MobView>(mob: &mut C, y_rot: f32, aggressive: bool) {
    if let Some(steering) = steering(mob) {
        steering.y_rot = y_rot;
        steering.aggressive = aggressive;
    }
}

fn steered<C: MobView>(mob: &mut C) -> bool {
    matches!(mob.controls().movement.style, MoveStyle::Cube(_))
}

pub fn look_at_target<C: MobView>(mob: &mut C, target: &Glimpse) {
    let body = mob.parts().0;
    let [y_rot, x_rot] = look_at_rotation(body.position(), body.eye_y(), target, [body.y_rot(), body.x_rot()], LOOK_SPEED);
    body.set_x_rot(x_rot);
    body.set_y_rot(y_rot);
}

pub(crate) fn hop_towards<C: MobView>(mob: &mut C, target: &Glimpse) {
    look_at_target(mob, target);
    let y_rot = mob.body().y_rot();
    set_direction(mob, y_rot, true);
}

pub(crate) fn halt_hopping<C: MobView>(mob: &mut C) {
    if steered(mob) {
        mob.controls().movement.set_wanted_movement(0.0);
    }
}

pub fn square_look<C: CubeView>(mob: &mut C) {
    let squared = mob.swallowed();
    let look = &mut mob.controls().look;
    if squared {
        look.style = LookStyle::Squared;
    } else if look.style == LookStyle::Squared {
        look.style = LookStyle::Default;
    }
}

fn turn_cube(body: &mut (impl Controlled + ?Sized), steering: &CubeSteering) {
    let y_rot = rotlerp(body.y_rot(), steering.y_rot, MAX_TURN);
    body.set_y_rot(y_rot);
    let y_rot = body.y_rot();
    body.set_y_head_rot(y_rot);
    body.set_y_body_rot(y_rot);
}

pub fn hold_cube(body: &mut (impl Controlled + ?Sized), controls: &Controls) {
    let MoveStyle::Cube(steering) = &controls.movement.style else {
        return;
    };
    if controls.held || controls.move_paused {
        return;
    }
    turn_cube(body, steering);
    body.set_zza(0.0);
}

pub fn cube_steer<C: CubeView>(mob: &mut C) {
    let MoveStyle::Cube(mut steering) = mob.controls().movement.style else {
        return;
    };
    if mob.controls().held || mob.controls().move_paused || mob.swallowed() {
        return;
    }
    let (body, controls) = mob.parts();
    turn_cube(body, &steering);
    if controls.movement.operation() != Operation::MoveTo {
        body.set_zza(0.0);
        return;
    }
    controls.movement.set_wait();
    let speed = (controls.movement.speed_modifier() * body.movement_speed()) as f32;
    body.set_speed(speed);
    if !body.on_ground() {
        return;
    }
    let delay = steering.jump_delay;
    steering.jump_delay -= 1;
    if delay > 0 {
        body.set_xxa(0.0);
        body.set_zza(0.0);
        body.set_speed(0.0);
        mob.controls().movement.style = MoveStyle::Cube(steering);
        return;
    }
    steering.jump_delay = mob.cube_jump_delay();
    if steering.aggressive {
        steering.jump_delay /= AGGRESSIVE_DELAY_DIVISOR;
    }
    mob.controls().movement.style = MoveStyle::Cube(steering);
    mob.controls().jump.jump();
    mob.play_cube_jump_sound();
}

pub struct CubeFloatGoal;

impl<C: CubeView> Goal<C> for CubeFloatGoal {
    fn debug_name(&self) -> &'static str {
        "CubeMobFloatGoal"
    }

    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Jump, Flag::Move])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        mob.body().in_liquid_and_affected() && steered(mob)
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &mut C) {
        if mob.random().next_float() < JUMP_CHANCE {
            mob.controls().jump.jump();
        }
        if steered(mob) {
            mob.controls().movement.set_wanted_movement(FLOAT_SPEED);
        }
    }
}

#[derive(Default)]
pub struct CubeAttackGoal {
    grow_tired_timer: i32,
}

impl CubeAttackGoal {
    fn attackable<C: CubeView>(mob: &C) -> bool {
        mob.target().and_then(|id| mob.combatant(id)).is_some_and(|target| can_attack(mob, &target))
    }
}

impl<C: CubeView> Goal<C> for CubeAttackGoal {
    fn debug_name(&self) -> &'static str {
        "CubeMobAttackGoal"
    }

    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Look])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        CubeAttackGoal::attackable(mob) && steered(mob)
    }

    fn start(&mut self, _mob: &mut C) {
        self.grow_tired_timer = reduced_tick_delay(TIRED_TICKS);
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        if !CubeAttackGoal::attackable(mob) {
            return false;
        }
        self.grow_tired_timer -= 1;
        self.grow_tired_timer > 0
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &mut C) {
        if let Some(target) = mob.target().and_then(|id| mob.glimpse(id)) {
            look_at_target(mob, &target);
        }
        let y_rot = mob.body().y_rot();
        let aggressive = mob.cube_deals_damage();
        set_direction(mob, y_rot, aggressive);
    }
}

#[derive(Default)]
pub struct CubeRandomDirectionGoal {
    chosen_degrees: f32,
    next_randomize_time: i32,
}

impl<C: CubeView> Goal<C> for CubeRandomDirectionGoal {
    fn debug_name(&self) -> &'static str {
        "CubeMobRandomDirectionGoal"
    }

    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Look])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        let body = mob.body();
        mob.target().is_none() && (body.on_ground() || body.in_liquid_and_affected() || mob.levitating()) && steered(mob)
    }

    fn tick(&mut self, mob: &mut C) {
        self.next_randomize_time -= 1;
        if self.next_randomize_time <= 0 {
            let delay = RANDOMIZE_MIN + mob.random().next_int_bounded(RANDOMIZE_SPREAD);
            self.next_randomize_time = adjusted_tick_delay(false, delay);
            self.chosen_degrees = mob.random().next_int_bounded(FULL_TURN) as f32;
        }
        let degrees = self.chosen_degrees;
        set_direction(mob, degrees, false);
    }
}

#[derive(Default)]
pub struct CubeSearchForItemsGoal {
    target: Option<Glimpse>,
}

impl<C: CubeView> Goal<C> for CubeSearchForItemsGoal {
    fn debug_name(&self) -> &'static str {
        "SulfurCubeSearchForItemsGoal"
    }

    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Look])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        self.target = mob.swallow_candidate();
        self.target.is_some()
    }

    fn tick(&mut self, mob: &mut C) {
        if let Some(target) = self.target {
            hop_towards(mob, &target);
        }
    }
}

pub struct CubeKeepOnJumpingGoal;

impl<C: CubeView> Goal<C> for CubeKeepOnJumpingGoal {
    fn debug_name(&self) -> &'static str {
        "CubeMobKeepOnJumpingGoal"
    }

    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Jump, Flag::Move])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        !mob.riding()
    }

    fn tick(&mut self, mob: &mut C) {
        if steered(mob) {
            mob.controls().movement.set_wanted_movement(HOP_SPEED);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constructed_direction_turns_radians_into_degrees() {
        let MoveStyle::Cube(steering) = constructed_steering(std::f32::consts::PI) else {
            panic!("cubes steer like cubes");
        };
        assert_eq!(steering.y_rot, 180.0);
        assert_eq!(steering.jump_delay, 0);
        assert!(!steering.aggressive);
    }
}
