use calcite_java::mth;
use calcite_random::RandomSource;

use super::avoid::AvoidEntityGoal;
use super::fox::{FOX_CROUCHING, FOX_DEFENDING, FOX_FACEPLANTED, FOX_INTERESTED, FOX_POUNCING, FOX_SITTING, FOX_SLEEPING, FoxSound, FoxView};
use super::melee::MeleeAttackGoal;
use super::move_to_block::MoveToBlock;
use super::target::NearestAttackableTargetGoal;
use crate::combat::{CombatTargeting, Combatant, Prey};
use crate::controls::Controlled;
use crate::flags::{Flag, Flags};
use crate::mob::{Glimpse, Threats};
use crate::selector::{Goal, reduced_tick_delay};

const STALK_DISTANCE_SQR: f64 = 36.0;
const STALK_SPEED: f64 = 1.5;
const POUNCE_LOOK: [f32; 2] = [60.0, 30.0];
const POUNCE_PUSH: f64 = 0.8;
const POUNCE_LIFT: f64 = 0.9;
const POUNCE_STEADY: f32 = 0.05;
const POUNCE_LEVEL: f32 = 0.03;
const POUNCE_TILT: f32 = 15.0;
const POUNCE_TILT_LERP: f32 = 0.2;
const POUNCE_UP_BIAS: f32 = 6.5;
const POUNCE_EPSILON: f32 = 1.0E-5;
const POUNCE_REACH: f32 = 2.0;
const FACEPLANT_X_ROT: f32 = 60.0;
const BERRY_WAIT: i32 = 40;
const BERRY_RECALCULATE: i32 = 100;
const BERRY_REACH: f64 = 2.0;
const SNIFF_CHANCE: f32 = 0.05;
const ITEM_ODDS: i32 = 10;
const ITEM_SPEED: f64 = 1.2_f32 as f64;
const TRUST_INTERVAL: i32 = 10;
const STALKABLE: [&str; 2] = ["Chicken", "Rabbit"];

pub struct FoxAvoidGoal {
    avoid: AvoidEntityGoal,
    threats: Threats,
}

impl FoxAvoidGoal {
    pub fn new(threats: Threats, max_dist: f32, walk_speed_modifier: f64, sprint_speed_modifier: f64) -> FoxAvoidGoal {
        FoxAvoidGoal { avoid: AvoidEntityGoal::new(threats, max_dist, walk_speed_modifier, sprint_speed_modifier), threats }
    }

    fn feared<C: FoxView>(&self, mob: &C, candidate: &Combatant) -> bool {
        if mob.has(FOX_DEFENDING) {
            return false;
        }
        match self.threats {
            Threats::Players => !mob.discrete(candidate.glimpse.id) && !candidate.creative_or_spectator && !mob.trusts(candidate.glimpse.id),
            Threats::Wolves => !candidate.tame,
            _ => true,
        }
    }
}

impl<C: FoxView> Goal<C> for FoxAvoidGoal {
    fn debug_name(&self) -> &'static str {
        "AvoidEntityGoal"
    }

    fn flags(&self) -> Flags {
        Goal::<C>::flags(&self.avoid)
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        let candidates = self.avoid.candidates(mob).into_iter().filter(|candidate| self.feared(mob, candidate)).collect();
        self.avoid.can_use_among(mob, candidates)
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        Goal::<C>::can_continue_to_use(&mut self.avoid, mob)
    }

    fn start(&mut self, mob: &mut C) {
        Goal::<C>::start(&mut self.avoid, mob);
    }

    fn stop(&mut self, mob: &mut C) {
        Goal::<C>::stop(&mut self.avoid, mob);
    }

    fn tick(&mut self, mob: &mut C) {
        self.avoid.tick_away(mob);
    }
}

fn live_target<C: FoxView>(mob: &C) -> Option<Glimpse> {
    mob.target().and_then(|id| mob.glimpse(id)).filter(|target| target.alive)
}

fn look_at<C: FoxView>(mob: &mut C, target: &Glimpse, [y_speed, x_angle]: [f32; 2]) {
    mob.controls().look.set_look_at_with([target.position[0], target.eye_y, target.position[2]], y_speed, x_angle);
}

fn head_limits<C: FoxView>(mob: &C) -> [f32; 2] {
    [mob.body().max_head_y_rot() as f32, mob.body().max_head_x_rot() as f32]
}

#[derive(Default)]
pub struct StalkPreyGoal;

impl<C: FoxView> Goal<C> for StalkPreyGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move, Flag::Look])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        if mob.has(FOX_SLEEPING) {
            return false;
        }
        let Some(target) = live_target(mob) else {
            return false;
        };
        STALKABLE.iter().any(|class| mob.entity_is(target.id, class))
            && mob.distance_to_sqr(target.position) > STALK_DISTANCE_SQR
            && !mob.has(FOX_CROUCHING)
            && !mob.has(FOX_INTERESTED)
            && !mob.jumping()
    }

    fn start(&mut self, mob: &mut C) {
        mob.set_fox_flag(FOX_SITTING, false);
        mob.set_fox_flag(FOX_FACEPLANTED, false);
    }

    fn stop(&mut self, mob: &mut C) {
        let target = mob.target().and_then(|id| mob.glimpse(id));
        match target.filter(|target| mob.path_clear(target.position)) {
            Some(target) => {
                mob.set_fox_flag(FOX_INTERESTED, true);
                mob.set_fox_flag(FOX_CROUCHING, true);
                mob.stop_navigation();
                let limits = head_limits(mob);
                look_at(mob, &target, limits);
            }
            None => {
                mob.set_fox_flag(FOX_INTERESTED, false);
                mob.set_fox_flag(FOX_CROUCHING, false);
            }
        }
    }

    fn tick(&mut self, mob: &mut C) {
        let Some(target) = mob.target().and_then(|id| mob.glimpse(id)) else {
            return;
        };
        let limits = head_limits(mob);
        look_at(mob, &target, limits);
        if mob.distance_to_sqr(target.position) <= STALK_DISTANCE_SQR {
            mob.set_fox_flag(FOX_INTERESTED, true);
            mob.set_fox_flag(FOX_CROUCHING, true);
            mob.stop_navigation();
        } else {
            mob.move_to_entity(target.id, STALK_SPEED);
        }
    }
}

#[derive(Default)]
pub struct FoxPounceGoal;

fn distance_to(from: [f64; 3], to: [f64; 3]) -> f32 {
    let [dx, dy, dz] = [0, 1, 2].map(|axis| (from[axis] - to[axis]) as f32);
    (dx * dx + dy * dy + dz * dz).sqrt()
}

impl FoxPounceGoal {
    fn tilt<C: FoxView>(mob: &mut C) {
        let movement = mob.body().delta_movement();
        let x_rot = mob.body().x_rot();
        let (body, _) = mob.parts();
        if movement[1] * movement[1] < f64::from(POUNCE_LEVEL) && x_rot != 0.0 {
            body.set_x_rot(x_rot + POUNCE_TILT_LERP * mth::wrap_degrees(-x_rot));
            return;
        }
        let direction = (movement[0] * movement[0] + movement[2] * movement[2]).sqrt();
        let jumping = mob.jumping();
        let bias = if jumping && movement[1] > 0.0 { POUNCE_UP_BIAS } else { 1.0 };
        let biased_y = movement[1] * f64::from(bias);
        let length = (direction * direction + biased_y * biased_y).sqrt();
        if length > f64::from(POUNCE_EPSILON) {
            let rotation = mth::rad_to_deg(java_signum(-biased_y) * calcite_math::acos(direction / length));
            let (body, _) = mob.parts();
            body.set_x_rot(rotation as f32);
        }
    }
}

impl<C: FoxView> Goal<C> for FoxPounceGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move, Flag::Jump])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        if !mob.fully_crouched() {
            return false;
        }
        let Some(target) = live_target(mob) else {
            return false;
        };
        let clear = mob.path_clear(target.position);
        if !clear {
            mob.create_path_to(target.id);
            mob.set_fox_flag(FOX_CROUCHING, false);
            mob.set_fox_flag(FOX_INTERESTED, false);
        }
        clear
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        if live_target(mob).is_none() {
            return false;
        }
        let y = mob.body().delta_movement()[1];
        let settled = y * y < f64::from(POUNCE_STEADY) && mob.body().x_rot().abs() < POUNCE_TILT && mob.body().on_ground();
        !settled && !mob.has(FOX_FACEPLANTED)
    }

    fn is_interruptable(&self) -> bool {
        false
    }

    fn start(&mut self, mob: &mut C) {
        let (body, _) = mob.parts();
        body.set_jumping(true);
        mob.set_fox_flag(FOX_POUNCING, true);
        mob.set_fox_flag(FOX_INTERESTED, false);
        if let Some(target) = mob.target().and_then(|id| mob.glimpse(id)) {
            look_at(mob, &target, POUNCE_LOOK);
            let position = mob.body().position();
            let [x, y, z] = [0, 1, 2].map(|axis| target.position[axis] - position[axis]);
            let length = (x * x + y * y + z * z).sqrt();
            let [ux, uz] = if length < f64::from(POUNCE_EPSILON) { [0.0; 2] } else { [x / length, z / length] };
            let (body, _) = mob.parts();
            body.push([ux * POUNCE_PUSH, POUNCE_LIFT, uz * POUNCE_PUSH]);
        }
        mob.stop_navigation();
    }

    fn stop(&mut self, mob: &mut C) {
        mob.set_fox_flag(FOX_CROUCHING, false);
        mob.reset_crouch();
        mob.set_fox_flag(FOX_INTERESTED, false);
        mob.set_fox_flag(FOX_POUNCING, false);
    }

    fn tick(&mut self, mob: &mut C) {
        let target = mob.target().and_then(|id| mob.glimpse(id));
        if let Some(target) = &target {
            look_at(mob, target, POUNCE_LOOK);
        }
        if !mob.has(FOX_FACEPLANTED) {
            FoxPounceGoal::tilt(mob);
        }
        if let Some(target) = target.filter(|target| distance_to(mob.body().position(), target.position) <= POUNCE_REACH) {
            mob.hurt_target(target.id);
            return;
        }
        let body = mob.body();
        if body.x_rot() > 0.0 && body.on_ground() && body.delta_movement()[1] as f32 != 0.0 && mob.on_snow() {
            let (body, _) = mob.parts();
            body.set_x_rot(FACEPLANT_X_ROT);
            mob.set_target(None);
            mob.set_fox_flag(FOX_FACEPLANTED, true);
        }
    }
}

pub struct FoxMeleeAttackGoal {
    melee: MeleeAttackGoal,
}

impl FoxMeleeAttackGoal {
    pub fn new(speed: f64, following_even_if_not_seen: bool) -> FoxMeleeAttackGoal {
        FoxMeleeAttackGoal { melee: MeleeAttackGoal::new(speed, following_even_if_not_seen).biting() }
    }
}

impl<C: FoxView> Goal<C> for FoxMeleeAttackGoal {
    fn flags(&self) -> Flags {
        Goal::<C>::flags(&self.melee)
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        let still = mob.has(FOX_SITTING) || mob.has(FOX_SLEEPING) || mob.has(FOX_CROUCHING) || mob.has(FOX_FACEPLANTED);
        !still && self.melee.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        self.melee.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &mut C) {
        mob.set_fox_flag(FOX_INTERESTED, false);
        self.melee.start(mob);
    }

    fn stop(&mut self, mob: &mut C) {
        Goal::<C>::stop(&mut self.melee, mob);
    }

    fn requires_update_every_tick(&self) -> bool {
        Goal::<C>::requires_update_every_tick(&self.melee)
    }

    fn tick(&mut self, mob: &mut C) {
        self.melee.tick(mob);
    }
}

pub struct FoxEatBerriesGoal {
    seek: MoveToBlock,
    ticks_waited: i32,
    blue: bool,
}

impl FoxEatBerriesGoal {
    /// The Aether's `FoxEatBerryBushGoal`.
    pub fn blue(speed_modifier: f64, search_range: i32, vertical_search_range: i32) -> FoxEatBerriesGoal {
        FoxEatBerriesGoal { blue: true, ..FoxEatBerriesGoal::new(speed_modifier, search_range, vertical_search_range) }
    }

    fn wanted<C: FoxView>(&self) -> fn(&C, [i32; 3]) -> bool {
        if self.blue { C::ripe_blue_berries } else { C::ripe_berries }
    }

    pub fn new(speed_modifier: f64, search_range: i32, vertical_search_range: i32) -> FoxEatBerriesGoal {
        FoxEatBerriesGoal { seek: MoveToBlock::new(speed_modifier, search_range, vertical_search_range).accepting(BERRY_REACH), ticks_waited: 0, blue: false }
    }
}

fn above([x, y, z]: [i32; 3]) -> [i32; 3] {
    [x, y + 1, z]
}

impl<C: FoxView> Goal<C> for FoxEatBerriesGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move, Flag::Jump])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        !mob.has(FOX_SLEEPING) && self.seek.can_use(mob, self.wanted::<C>())
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        self.seek.within_tries() && self.wanted::<C>()(mob, self.seek.block)
    }

    fn start(&mut self, mob: &mut C) {
        self.ticks_waited = 0;
        mob.set_fox_flag(FOX_SITTING, false);
        self.seek.start(mob);
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &mut C) {
        if self.seek.reached_target {
            if self.ticks_waited >= BERRY_WAIT {
                if self.blue {
                    mob.pick_blue_berries(self.seek.block);
                } else {
                    mob.pick_berries(self.seek.block);
                }
            } else {
                self.ticks_waited += 1;
            }
        } else if mob.random().next_float() < SNIFF_CHANCE {
            mob.fox_sound(FoxSound::Sniff);
        }
        self.seek.tick(mob, above(self.seek.block), |tries| tries % BERRY_RECALCULATE == 0);
    }
}

#[derive(Default)]
pub struct FoxSearchForItemsGoal;

impl<C: FoxView> Goal<C> for FoxSearchForItemsGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        if !mob.mouth_empty() || mob.target().is_some() || mob.last_hurt_by_mob().is_some() || !mob.can_move() {
            return false;
        }
        if mob.random().next_int_bounded(reduced_tick_delay(ITEM_ODDS)) != 0 {
            return false;
        }
        !mob.loose_items().is_empty() && mob.mouth_empty()
    }

    fn start(&mut self, mob: &mut C) {
        if let Some(&item) = mob.loose_items().first() {
            mob.move_to_entity(item, ITEM_SPEED);
        }
    }

    fn tick(&mut self, mob: &mut C) {
        let items = mob.loose_items();
        if let Some(&item) = items.first().filter(|_| mob.mouth_empty()) {
            mob.move_to_entity(item, ITEM_SPEED);
        }
    }
}

pub struct DefendTrustedTargetGoal {
    nearest: NearestAttackableTargetGoal,
    built_range: f64,
    trusted_last_hurt_by: Option<i32>,
    trusted_hurt_time: i32,
    timestamp: i32,
}

impl DefendTrustedTargetGoal {
    pub fn new(built_range: f64) -> DefendTrustedTargetGoal {
        DefendTrustedTargetGoal {
            nearest: NearestAttackableTargetGoal::with(Prey::Class("LivingEntity"), TRUST_INTERVAL, false, None),
            built_range,
            trusted_last_hurt_by: None,
            trusted_hurt_time: 0,
            timestamp: 0,
        }
    }
}

impl<C: FoxView> Goal<C> for DefendTrustedTargetGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Target])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        let interval = reduced_tick_delay(TRUST_INTERVAL);
        if mob.random().next_int_bounded(interval) != 0 {
            return false;
        }
        let Some(trusted) = mob.trusted().into_iter().next() else {
            return false;
        };
        self.trusted_last_hurt_by = trusted.hurt_by;
        self.trusted_hurt_time = trusted.hurt_by_time;
        if trusted.hurt_by_time == self.timestamp {
            return false;
        }
        let Some(culprit) = trusted.hurt_by.and_then(|id| mob.combatant(id)) else {
            return false;
        };
        if !mob.hurt_something(culprit.glimpse.id) || mob.trusts(culprit.glimpse.id) {
            return false;
        }
        let conditions = CombatTargeting::new().range(self.built_range);
        self.nearest.tracking.can_attack(mob, &culprit, conditions)
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        self.nearest.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &mut C) {
        mob.set_target(self.trusted_last_hurt_by);
        self.nearest.target = self.trusted_last_hurt_by;
        self.timestamp = self.trusted_hurt_time;
        mob.fox_sound(FoxSound::Aggro);
        mob.set_fox_flag(FOX_DEFENDING, true);
        mob.set_fox_flag(FOX_SLEEPING, false);
        self.nearest.start(mob);
    }

    fn stop(&mut self, mob: &mut C) {
        Goal::<C>::stop(&mut self.nearest, mob);
    }
}

fn java_signum(value: f64) -> f64 {
    if value == 0.0 || value.is_nan() { value } else { value.signum() }
}
