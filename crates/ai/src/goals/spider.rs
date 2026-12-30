use calcite_random::RandomSource;

use super::melee::MeleeAttackGoal;
use super::target::NearestAttackableTargetGoal;
use crate::combat::CombatView;
use crate::controls::Controlled;
use crate::flags::{Flag, Flags};
use crate::opening::{Bystander, Fact, Opening};
use crate::selector::{Goal, reduced_tick_delay};

const BRIGHT: f32 = 0.5;
const GIVE_UP_CHANCE: i32 = 100;
const LEAP_MIN_SQUARED: f64 = 4.0;
const LEAP_MAX_SQUARED: f64 = 16.0;
const LEAP_INTERVAL: i32 = 5;
const LEAP_SPEED: f64 = 0.4;
const LEAP_MOMENTUM: f64 = 0.2;
const LEAP_EPSILON: f64 = 1.0E-7;
const ATTACK_SPEED: f64 = 1.0;

pub trait LeaperView: CombatView {
    fn delta_movement(&self) -> [f64; 3];

    fn set_delta_movement(&mut self, delta: [f64; 3]);
}

pub trait SpiderView: CombatView {
    fn is_vehicle(&self) -> bool;

    fn light_magic_value(&self) -> f32;
}

pub struct LeapAtTargetGoal {
    target: Option<i32>,
    yd: f32,
}

impl LeapAtTargetGoal {
    pub fn new(yd: f32) -> LeapAtTargetGoal {
        LeapAtTargetGoal { target: None, yd }
    }
}

impl<C: LeaperView> Goal<C> for LeapAtTargetGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Jump, Flag::Move])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        if mob.has_controlling_passenger() {
            return false;
        }
        self.target = mob.target();
        let Some(target) = self.target.and_then(|id| mob.glimpse(id)) else {
            return false;
        };
        let distance = mob.distance_to_sqr(target.position);
        if !(LEAP_MIN_SQUARED..=LEAP_MAX_SQUARED).contains(&distance) || !mob.body().on_ground() {
            return false;
        }
        mob.random().next_int_bounded(reduced_tick_delay(LEAP_INTERVAL)) == 0
    }

    fn opening(&self) -> Opening {
        Opening::When(Fact::Target)
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        !mob.body().on_ground()
    }

    fn start(&mut self, mob: &mut C) {
        let Some(target) = self.target.and_then(|id| mob.glimpse(id)) else {
            return;
        };
        let movement = mob.delta_movement();
        let [x, _, z] = mob.body().position();
        let mut delta = [target.position[0] - x, 0.0, target.position[2] - z];
        let length_sqr = delta[0] * delta[0] + delta[2] * delta[2];
        if length_sqr > LEAP_EPSILON {
            let length = length_sqr.sqrt();
            delta = [0, 1, 2].map(|axis| delta[axis] / length * LEAP_SPEED + movement[axis] * LEAP_MOMENTUM);
        }
        mob.set_delta_movement([delta[0], f64::from(self.yd), delta[2]]);
    }
}

pub struct SpiderAttackGoal {
    melee: MeleeAttackGoal,
}

impl Default for SpiderAttackGoal {
    fn default() -> SpiderAttackGoal {
        SpiderAttackGoal { melee: MeleeAttackGoal::new(ATTACK_SPEED, true) }
    }
}

impl<C: SpiderView> Goal<C> for SpiderAttackGoal {
    fn flags(&self) -> Flags {
        Goal::<C>::flags(&self.melee)
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        self.melee.can_use(mob) && !mob.is_vehicle()
    }

    fn opening(&self) -> Opening {
        Goal::<C>::opening(&self.melee)
    }

    fn reclaim(&mut self, opening: Opening) {
        Goal::<C>::reclaim(&mut self.melee, opening);
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        if mob.light_magic_value() >= BRIGHT && mob.random().next_int_bounded(GIVE_UP_CHANCE) == 0 {
            mob.set_target(None);
            return false;
        }
        self.melee.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &mut C) {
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

pub struct SpiderTargetGoal {
    nearest: NearestAttackableTargetGoal,
}

impl SpiderTargetGoal {
    pub fn new(nearest: NearestAttackableTargetGoal) -> SpiderTargetGoal {
        SpiderTargetGoal { nearest }
    }
}

impl<C: SpiderView> Goal<C> for SpiderTargetGoal {
    fn flags(&self) -> Flags {
        Goal::<C>::flags(&self.nearest)
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        mob.light_magic_value() < BRIGHT && self.nearest.can_use(mob)
    }

    fn opening(&self) -> Opening {
        match Goal::<C>::opening(&self.nearest) {
            Opening::Roll { adult, .. } => Opening::ShadedRoll(adult),
            other => other,
        }
    }

    fn misses(&self, around: &dyn Bystander) -> bool {
        Goal::<C>::misses(&self.nearest, around)
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        self.nearest.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &mut C) {
        self.nearest.start(mob);
    }

    fn stop(&mut self, mob: &mut C) {
        Goal::<C>::stop(&mut self.nearest, mob);
    }

    fn requires_update_every_tick(&self) -> bool {
        Goal::<C>::requires_update_every_tick(&self.nearest)
    }

    fn tick(&mut self, mob: &mut C) {
        self.nearest.tick(mob);
    }
}
