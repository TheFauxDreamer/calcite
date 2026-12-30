use std::f64::consts::TAU;

use calcite_random::RandomSource;

use crate::controls::{Controlled, Controls};
use crate::flags::{Flag, Flags};
use crate::mob::{AnimalView, MobView, MobWatcherView};
use super::trader::TraderView;
use crate::opening::{Bystander, Opening};
use crate::selector::{Goal, adjusted_tick_delay};
use crate::targeting::{Targeting, eye_origin};

const LOOK_AROUND_CHANCE: f32 = 0.02;
const LOOK_AROUND_TICKS: i32 = 20;
const DEFAULT_PROBABILITY: f32 = 0.02;
const LOOK_AT_TICKS: i32 = 40;
const KIN_VERTICAL_SCAN: f64 = 3.0;
const TRADING_LOOK_DISTANCE: f32 = 8.0;

#[derive(Default)]
pub struct RandomLookAroundGoal {
    relative: [f64; 2],
    look_time: i32,
}

impl RandomLookAroundGoal {
    fn look_on(&mut self) -> [f64; 2] {
        self.look_time -= 1;
        self.relative
    }
}

impl<C: MobView> Goal<C> for RandomLookAroundGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move, Flag::Look])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        mob.random().next_float() < LOOK_AROUND_CHANCE
    }

    fn opening(&self) -> Opening {
        Opening::Chance(LOOK_AROUND_CHANCE)
    }

    fn persists(&self, _around: &dyn Bystander) -> bool {
        self.look_time >= 0
    }

    fn can_continue_to_use(&mut self, _mob: &mut C) -> bool {
        self.look_time >= 0
    }

    fn start(&mut self, mob: &mut C) {
        let angle = TAU * mob.random().next_double();
        self.relative = [calcite_math::cos(angle), calcite_math::sin(angle)];
        self.look_time = LOOK_AROUND_TICKS + mob.random().next_int_bounded(LOOK_AROUND_TICKS);
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &mut C) {
        let relative = self.look_on();
        let (body, controls) = mob.parts();
        gaze_at(body, controls, relative);
    }

    fn only_gazes(&self) -> bool {
        true
    }

    fn gaze(&mut self) -> Option<[f64; 2]> {
        Some(self.look_on())
    }
}

pub fn gaze_at(body: &(impl Controlled + ?Sized), controls: &mut Controls, [east, south]: [f64; 2]) {
    let [x, _, z] = body.position();
    controls.look.set_look_at(body, [x + east, body.eye_y(), z + south]);
}

pub(crate) struct Gaze {
    pub(crate) look_at: Option<i32>,
    pub(crate) look_distance: f32,
    look_time: i32,
    pub(crate) probability: f32,
    only_horizontal: bool,
    sees_invisible: bool,
}

impl Gaze {
    pub(crate) fn new(look_distance: f32, probability: f32, only_horizontal: bool) -> Gaze {
        Gaze {
            look_at: None,
            look_distance,
            look_time: 0,
            probability,
            only_horizontal,
            sees_invisible: false,
        }
    }

    pub(crate) fn targeting(&self) -> Targeting {
        let targeting = Targeting::non_combat().range(f64::from(self.look_distance));
        if self.sees_invisible { targeting.ignore_invisibility_testing() } else { targeting }
    }

    pub(crate) fn can_continue_to_use<C: MobView>(&self, mob: &mut C) -> bool {
        let Some(target) = self.look_at.and_then(|id| mob.glimpse(id)).filter(|target| target.alive) else {
            return false;
        };
        let range = self.look_distance * self.look_distance;
        mob.distance_to_sqr(target.position) <= f64::from(range) && self.look_time > 0
    }

    pub(crate) fn start<C: MobView>(&mut self, mob: &mut C) {
        let ticks = LOOK_AT_TICKS + mob.random().next_int_bounded(LOOK_AT_TICKS);
        self.look_time = adjusted_tick_delay(false, ticks);
    }

    pub(crate) fn tick<C: MobView>(&mut self, mob: &mut C) {
        let Some(target) = self.look_at.and_then(|id| mob.glimpse(id)).filter(|target| target.alive) else {
            return;
        };
        let (body, controls) = mob.parts();
        let target_y = if self.only_horizontal { body.eye_y() } else { target.eye_y };
        controls.look.set_look_at(body, [target.position[0], target_y, target.position[2]]);
        self.look_time -= 1;
    }
}

pub struct LookAtPlayerGoal {
    gaze: Gaze,
    flags: Flags,
    name: &'static str,
}

impl LookAtPlayerGoal {
    pub fn new(look_distance: f32) -> LookAtPlayerGoal {
        LookAtPlayerGoal::with(look_distance, DEFAULT_PROBABILITY, false)
    }

    pub fn with(look_distance: f32, probability: f32, only_horizontal: bool) -> LookAtPlayerGoal {
        LookAtPlayerGoal {
            gaze: Gaze::new(look_distance, probability, only_horizontal),
            flags: Flags::of(&[Flag::Look]),
            name: "LookAtPlayerGoal",
        }
    }

    /// Whether it finds the invisible from as far as others.
    pub fn seeing_invisible(mut self) -> LookAtPlayerGoal {
        self.gaze.sees_invisible = true;
        self
    }

    pub fn interact(look_distance: f32, probability: f32) -> LookAtPlayerGoal {
        LookAtPlayerGoal {
            flags: Flags::of(&[Flag::Look, Flag::Move]),
            name: "InteractGoal",
            ..LookAtPlayerGoal::with(look_distance, probability, false)
        }
    }
}

impl<C: MobView> Goal<C> for LookAtPlayerGoal {
    fn debug_name(&self) -> &'static str {
        self.name
    }

    fn flags(&self) -> Flags {
        self.flags
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        if mob.random().next_float() >= self.gaze.probability {
            return false;
        }
        let origin = eye_origin(mob);
        let riders: Vec<i32> = mob.players().iter().filter(|player| mob.carries(player)).map(|player| player.glimpse.id).collect();
        self.gaze.look_at = self
            .gaze
            .targeting()
            .nearest_player(mob, origin, |player| !riders.contains(&player.glimpse.id))
            .map(|player| player.glimpse.id);
        self.gaze.look_at.is_some()
    }

    fn opening(&self) -> Opening {
        Opening::Chance(self.gaze.probability)
    }

    fn misses(&self, around: &dyn Bystander) -> bool {
        !around.player_within(f64::from(self.gaze.look_distance))
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        self.gaze.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &mut C) {
        self.gaze.start(mob);
    }

    fn stop(&mut self, _mob: &mut C) {
        self.gaze.look_at = None;
    }

    fn tick(&mut self, mob: &mut C) {
        self.gaze.tick(mob);
    }
}

pub struct LookAtMobGoal {
    gaze: Gaze,
}

impl LookAtMobGoal {
    pub fn new(look_distance: f32) -> LookAtMobGoal {
        LookAtMobGoal {
            gaze: Gaze::new(look_distance, DEFAULT_PROBABILITY, false),
        }
    }
}

impl<C: MobWatcherView> Goal<C> for LookAtMobGoal {
    fn debug_name(&self) -> &'static str {
        "LookAtPlayerGoal"
    }

    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Look])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        if mob.random().next_float() >= self.gaze.probability {
            return false;
        }
        let distance = f64::from(self.gaze.look_distance);
        let origin = eye_origin(mob);
        let targeting = self.gaze.targeting();
        let mut best: Option<(f64, i32)> = None;
        for seen in mob.mobs_nearby([distance, KIN_VERTICAL_SCAN, distance]) {
            if !targeting.test(mob, &seen.glimpse, seen.seen_by_anyone, seen.visibility) {
                continue;
            }
            let distance = seen.glimpse.distance_to_sqr(origin);
            if best.is_none_or(|(nearest, _)| distance < nearest) {
                best = Some((distance, seen.glimpse.id));
            }
        }
        self.gaze.look_at = best.map(|(_, id)| id);
        self.gaze.look_at.is_some()
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        self.gaze.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &mut C) {
        self.gaze.start(mob);
    }

    fn stop(&mut self, _mob: &mut C) {
        self.gaze.look_at = None;
    }

    fn tick(&mut self, mob: &mut C) {
        self.gaze.tick(mob);
    }
}

pub struct LookAtTradingPlayerGoal {
    gaze: Gaze,
}

impl Default for LookAtTradingPlayerGoal {
    fn default() -> LookAtTradingPlayerGoal {
        LookAtTradingPlayerGoal {
            gaze: Gaze::new(TRADING_LOOK_DISTANCE, DEFAULT_PROBABILITY, false),
        }
    }
}

impl<C: TraderView> Goal<C> for LookAtTradingPlayerGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Look])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        let Some(player) = mob.trading_player() else {
            return false;
        };
        self.gaze.look_at = Some(player);
        true
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        self.gaze.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &mut C) {
        self.gaze.start(mob);
    }

    fn stop(&mut self, _mob: &mut C) {
        self.gaze.look_at = None;
    }

    fn tick(&mut self, mob: &mut C) {
        self.gaze.tick(mob);
    }
}

pub struct LookAtKinGoal {
    gaze: Gaze,
}

impl LookAtKinGoal {
    pub fn new(look_distance: f32) -> LookAtKinGoal {
        LookAtKinGoal {
            gaze: Gaze::new(look_distance, DEFAULT_PROBABILITY, false),
        }
    }
}

impl<C: AnimalView> Goal<C> for LookAtKinGoal {
    fn debug_name(&self) -> &'static str {
        "LookAtPlayerGoal"
    }

    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Look])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        if mob.random().next_float() >= self.gaze.probability {
            return false;
        }
        let distance = f64::from(self.gaze.look_distance);
        let origin = eye_origin(mob);
        let targeting = self.gaze.targeting();
        let mut best: Option<(f64, i32)> = None;
        for id in mob.same_kind_nearby([distance, KIN_VERTICAL_SCAN, distance]) {
            let Some(kin) = mob.animal(id) else {
                continue;
            };
            if !targeting.test(mob, &kin.glimpse, kin.seen_by_anyone, kin.visibility) {
                continue;
            }
            let distance = kin.glimpse.distance_to_sqr(origin);
            if best.is_none_or(|(nearest, _)| distance < nearest) {
                best = Some((distance, id));
            }
        }
        self.gaze.look_at = best.map(|(_, id)| id);
        self.gaze.look_at.is_some()
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        self.gaze.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &mut C) {
        self.gaze.start(mob);
    }

    fn stop(&mut self, _mob: &mut C) {
        self.gaze.look_at = None;
    }

    fn tick(&mut self, mob: &mut C) {
        self.gaze.tick(mob);
    }
}
