use calcite_random::RandomSource;

use super::animal::{BreedGoal, FollowParentGoal};
use super::avoid::AvoiderView;
use super::look::LookAtPlayerGoal;
use super::panic::PanicGoal;
use super::sun::{FleeSunGoal, SunView};
use super::tamable::Owner;
use super::village::{StrollThroughVillageGoal, VillageView, is_village};
use crate::combat::{CombatTargeting, Combatant};
use crate::controls::Controlled;
use crate::flags::{Flag, Flags};
use crate::mob::{AnimalView, Fluid};
use crate::selector::{Goal, reduced_tick_delay};

pub const FOX_SITTING: u8 = 1;
pub const FOX_CROUCHING: u8 = 4;
pub const FOX_INTERESTED: u8 = 8;
pub const FOX_POUNCING: u8 = 16;
pub const FOX_SLEEPING: u8 = 32;
pub const FOX_FACEPLANTED: u8 = 64;
pub const FOX_DEFENDING: u8 = 128;
const CLEARED: [u8; 6] = [FOX_INTERESTED, FOX_CROUCHING, FOX_SITTING, FOX_SLEEPING, FOX_DEFENDING, FOX_FACEPLANTED];
const FLOAT_DEPTH: f64 = 0.25;
const JUMP_CHANCE: f32 = 0.8;
const FACEPLANT_TICKS: i32 = 40;
const ALERT_RANGE: f64 = 12.0;
const SLEEP_WAIT: i32 = 140;
const SHELTER_INTERVAL: i32 = 100;
const PERCH_CHANCE: f32 = 0.02;
const PERCH_LOOKS: i32 = 2;
const PERCH_LOOK_SPREAD: i32 = 3;
const PERCH_LOOK_TICKS: i32 = 80;
const PERCH_LOOK_TICK_SPREAD: i32 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FoxSound {
    Aggro,
    Sniff,
    Bite,
}

pub trait FoxView: AvoiderView + AnimalView + VillageView + SunView {
    fn fox_flags(&self) -> u8;

    fn set_fox_flag(&mut self, flag: u8, on: bool);

    fn jumping(&self) -> bool;

    fn input_idle(&self) -> bool;

    fn thundering(&self) -> bool;

    fn in_powder_snow(&self) -> bool;

    fn has_shelter(&self) -> bool;

    fn alertables(&self) -> Vec<Combatant>;

    fn trusted(&self) -> Vec<Owner>;

    fn trusts(&self, id: i32) -> bool;

    fn discrete(&self, id: i32) -> bool;

    fn hurt_something(&self, id: i32) -> bool;

    fn path_clear(&self, target: [f64; 3]) -> bool;

    fn on_snow(&self) -> bool;

    fn mouth_empty(&self) -> bool;

    fn loose_items(&self) -> Vec<i32>;

    fn ripe_berries(&self, block: [i32; 3]) -> bool;

    fn pick_berries(&mut self, block: [i32; 3]);

    /// Whether a berry bush of The Aether's stands there.
    fn ripe_blue_berries(&self, _block: [i32; 3]) -> bool {
        false
    }

    fn pick_blue_berries(&mut self, _block: [i32; 3]) {}

    fn fox_sound(&mut self, sound: FoxSound);

    fn clear_partner_states(&mut self, partner: i32);

    fn fully_crouched(&self) -> bool;

    fn reset_crouch(&mut self);

    fn has(&self, flag: u8) -> bool {
        self.fox_flags() & flag != 0
    }

    fn can_move(&self) -> bool {
        !self.has(FOX_SLEEPING) && !self.has(FOX_SITTING) && !self.has(FOX_FACEPLANTED)
    }

    fn clear_states(&mut self) {
        for flag in CLEARED {
            self.set_fox_flag(flag, false);
        }
    }

    fn alertable(&mut self) -> bool
    where
        Self: Sized,
    {
        let targeting = CombatTargeting::new().range(ALERT_RANGE).ignore_line_of_sight();
        let candidates = self.alertables();
        candidates.iter().any(|candidate| targeting.test(self, candidate, |_| true))
    }
}

pub struct FoxFloatGoal;

impl<C: FoxView> Goal<C> for FoxFloatGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Jump])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        mob.fluid_height(Fluid::Floatable) > FLOAT_DEPTH || mob.in_lava()
    }

    fn start(&mut self, mob: &mut C) {
        mob.clear_states();
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &mut C) {
        if mob.random().next_float() < JUMP_CHANCE {
            mob.controls().jump.jump();
        }
    }
}

#[derive(Default)]
pub struct FaceplantGoal {
    countdown: i32,
}

impl<C: FoxView> Goal<C> for FaceplantGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Look, Flag::Jump, Flag::Move])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        mob.has(FOX_FACEPLANTED)
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        mob.has(FOX_FACEPLANTED) && self.countdown > 0
    }

    fn start(&mut self, _mob: &mut C) {
        self.countdown = reduced_tick_delay(FACEPLANT_TICKS);
    }

    fn stop(&mut self, mob: &mut C) {
        mob.set_fox_flag(FOX_FACEPLANTED, false);
    }

    fn tick(&mut self, _mob: &mut C) {
        self.countdown -= 1;
    }
}

pub struct FoxPanicGoal {
    panic: PanicGoal,
}

impl FoxPanicGoal {
    pub fn new(speed_modifier: f64) -> FoxPanicGoal {
        FoxPanicGoal { panic: PanicGoal::new(speed_modifier) }
    }
}

impl<C: FoxView> Goal<C> for FoxPanicGoal {
    fn flags(&self) -> Flags {
        Goal::<C>::flags(&self.panic)
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        !mob.has(FOX_DEFENDING) && self.panic.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        self.panic.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &mut C) {
        self.panic.start(mob);
    }

    fn stop(&mut self, mob: &mut C) {
        Goal::<C>::stop(&mut self.panic, mob);
    }

    fn panics(&self) -> bool {
        true
    }
}

pub struct FoxBreedGoal {
    breed: BreedGoal,
}

impl FoxBreedGoal {
    pub fn new(speed_modifier: f64) -> FoxBreedGoal {
        FoxBreedGoal { breed: BreedGoal::new(speed_modifier) }
    }
}

impl<C: FoxView> Goal<C> for FoxBreedGoal {
    fn flags(&self) -> Flags {
        Goal::<C>::flags(&self.breed)
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        self.breed.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        self.breed.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &mut C) {
        mob.clear_states();
        if let Some(partner) = self.breed.partner() {
            mob.clear_partner_states(partner);
        }
    }

    fn stop(&mut self, mob: &mut C) {
        Goal::<C>::stop(&mut self.breed, mob);
    }

    fn tick(&mut self, mob: &mut C) {
        self.breed.tick(mob);
    }
}

pub struct FoxFollowParentGoal {
    follow: FollowParentGoal,
}

impl FoxFollowParentGoal {
    pub fn new(speed_modifier: f64) -> FoxFollowParentGoal {
        FoxFollowParentGoal { follow: FollowParentGoal::new(speed_modifier) }
    }
}

impl<C: FoxView> Goal<C> for FoxFollowParentGoal {
    fn flags(&self) -> Flags {
        Goal::<C>::flags(&self.follow)
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        !mob.has(FOX_DEFENDING) && self.follow.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        !mob.has(FOX_DEFENDING) && self.follow.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &mut C) {
        mob.clear_states();
        self.follow.start(mob);
    }

    fn stop(&mut self, mob: &mut C) {
        Goal::<C>::stop(&mut self.follow, mob);
    }

    fn tick(&mut self, mob: &mut C) {
        self.follow.tick(mob);
    }
}

pub struct FoxStrollThroughVillageGoal {
    stroll: StrollThroughVillageGoal,
}

impl FoxStrollThroughVillageGoal {
    pub fn new(interval: i32) -> FoxStrollThroughVillageGoal {
        FoxStrollThroughVillageGoal { stroll: StrollThroughVillageGoal::new(interval) }
    }
}

fn fox_can_move<C: FoxView>(mob: &C) -> bool {
    !mob.has(FOX_SLEEPING) && !mob.has(FOX_SITTING) && !mob.has(FOX_DEFENDING) && mob.target().is_none()
}

impl<C: FoxView> Goal<C> for FoxStrollThroughVillageGoal {
    fn flags(&self) -> Flags {
        Goal::<C>::flags(&self.stroll)
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        self.stroll.can_use(mob) && fox_can_move(mob)
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        self.stroll.can_continue_to_use(mob) && fox_can_move(mob)
    }

    fn start(&mut self, mob: &mut C) {
        mob.clear_states();
        self.stroll.start(mob);
    }

    fn stop(&mut self, mob: &mut C) {
        Goal::<C>::stop(&mut self.stroll, mob);
    }

    fn tick(&mut self, mob: &mut C) {
        self.stroll.tick(mob);
    }
}

pub struct FoxLookAtPlayerGoal {
    look: LookAtPlayerGoal,
}

impl FoxLookAtPlayerGoal {
    pub fn new(look_distance: f32) -> FoxLookAtPlayerGoal {
        FoxLookAtPlayerGoal { look: LookAtPlayerGoal::new(look_distance) }
    }
}

fn unfocused<C: FoxView>(mob: &C) -> bool {
    !mob.has(FOX_FACEPLANTED) && !mob.has(FOX_INTERESTED)
}

impl<C: FoxView> Goal<C> for FoxLookAtPlayerGoal {
    fn flags(&self) -> Flags {
        Goal::<C>::flags(&self.look)
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        self.look.can_use(mob) && unfocused(mob)
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        self.look.can_continue_to_use(mob) && unfocused(mob)
    }

    fn start(&mut self, mob: &mut C) {
        self.look.start(mob);
    }

    fn stop(&mut self, mob: &mut C) {
        Goal::<C>::stop(&mut self.look, mob);
    }

    fn tick(&mut self, mob: &mut C) {
        self.look.tick(mob);
    }
}

pub struct SeekShelterGoal {
    speed_modifier: f64,
    interval: i32,
    wanted: [f64; 3],
}

impl SeekShelterGoal {
    pub fn new(speed_modifier: f64) -> SeekShelterGoal {
        SeekShelterGoal { speed_modifier, interval: reduced_tick_delay(SHELTER_INTERVAL), wanted: [0.0; 3] }
    }

    fn set_wanted_pos<C: FoxView>(&mut self, mob: &mut C) -> bool {
        match FleeSunGoal::hide_pos(mob) {
            Some(wanted) => {
                self.wanted = wanted;
                true
            }
            None => false,
        }
    }
}

impl<C: FoxView> Goal<C> for SeekShelterGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        if mob.has(FOX_SLEEPING) || mob.target().is_some() {
            return false;
        }
        let block = mob.body().block_position();
        if mob.thundering() && mob.can_see_sky(block) {
            return self.set_wanted_pos(mob);
        }
        if self.interval > 0 {
            self.interval -= 1;
            return false;
        }
        self.interval = SHELTER_INTERVAL;
        mob.bright_outside() && mob.can_see_sky(block) && !is_village(mob, block) && self.set_wanted_pos(mob)
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        !mob.navigation_done()
    }

    fn start(&mut self, mob: &mut C) {
        mob.clear_states();
        mob.move_to(self.wanted, self.speed_modifier);
    }
}

pub struct SleepGoal {
    countdown: i32,
}

impl SleepGoal {
    pub fn new(random: &mut impl RandomSource) -> SleepGoal {
        SleepGoal { countdown: random.next_int_bounded(reduced_tick_delay(SLEEP_WAIT)) }
    }

    fn can_sleep<C: FoxView>(&mut self, mob: &mut C) -> bool {
        if self.countdown > 0 {
            self.countdown -= 1;
            return false;
        }
        mob.bright_outside() && mob.has_shelter() && !mob.alertable() && !mob.in_powder_snow()
    }
}

impl<C: FoxView> Goal<C> for SleepGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move, Flag::Look, Flag::Jump])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        mob.input_idle() && (self.can_sleep(mob) || mob.has(FOX_SLEEPING))
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        self.can_sleep(mob)
    }

    fn start(&mut self, mob: &mut C) {
        mob.set_fox_flag(FOX_SITTING, false);
        mob.set_fox_flag(FOX_CROUCHING, false);
        mob.set_fox_flag(FOX_INTERESTED, false);
        let (body, _) = mob.parts();
        body.set_jumping(false);
        let position = body.position();
        mob.set_fox_flag(FOX_SLEEPING, true);
        mob.stop_navigation();
        mob.controls().movement.set_wanted_position(position, 0.0);
    }

    fn stop(&mut self, mob: &mut C) {
        self.countdown = mob.random().next_int_bounded(reduced_tick_delay(SLEEP_WAIT));
        mob.clear_states();
    }
}

#[derive(Default)]
pub struct PerchAndSearchGoal {
    rel: [f64; 2],
    look_time: i32,
    looks_remaining: i32,
}

impl PerchAndSearchGoal {
    fn reset_look<C: FoxView>(&mut self, mob: &mut C) {
        let angle = std::f64::consts::TAU * mob.random().next_double();
        self.rel = [calcite_math::cos(angle), calcite_math::sin(angle)];
        self.look_time = reduced_tick_delay(PERCH_LOOK_TICKS + mob.random().next_int_bounded(PERCH_LOOK_TICK_SPREAD));
    }
}

impl<C: FoxView> Goal<C> for PerchAndSearchGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move, Flag::Look])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        mob.last_hurt_by_mob().is_none()
            && mob.random().next_float() < PERCH_CHANCE
            && !mob.has(FOX_SLEEPING)
            && mob.target().is_none()
            && mob.navigation_done()
            && !mob.alertable()
            && !mob.has(FOX_POUNCING)
            && !mob.has(FOX_CROUCHING)
    }

    fn can_continue_to_use(&mut self, _mob: &mut C) -> bool {
        self.looks_remaining > 0
    }

    fn start(&mut self, mob: &mut C) {
        self.reset_look(mob);
        self.looks_remaining = PERCH_LOOKS + mob.random().next_int_bounded(PERCH_LOOK_SPREAD);
        mob.set_fox_flag(FOX_SITTING, true);
        mob.stop_navigation();
    }

    fn stop(&mut self, mob: &mut C) {
        mob.set_fox_flag(FOX_SITTING, false);
    }

    fn tick(&mut self, mob: &mut C) {
        self.look_time -= 1;
        if self.look_time <= 0 {
            self.looks_remaining -= 1;
            self.reset_look(mob);
        }
        let (body, controls) = mob.parts();
        let [x, _, z] = body.position();
        let wanted = [x + self.rel[0], body.eye_y(), z + self.rel[1]];
        let (y_speed, x_angle) = (body.max_head_y_rot() as f32, body.max_head_x_rot() as f32);
        controls.look.set_look_at_with(wanted, y_speed, x_angle);
    }
}
