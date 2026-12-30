use calcite_random::RandomSource;

use super::random_pos::{default_random_pos, land_random_pos};
use crate::controls::Controlled;
use crate::flags::{Flag, Flags};
use crate::mob::MobView;
use crate::opening::{Bystander, Fact, IDLE_LIMIT, Opening};
use crate::selector::{Goal, reduced_tick_delay};

const DEFAULT_INTERVAL: i32 = 120;
const WATER_AVOIDING_PROBABILITY: f32 = 0.001;
const HORIZONTAL: i32 = 10;
const VERTICAL: i32 = 7;
const HORIZONTAL_IN_WATER: i32 = 15;
const HORIZONTAL_FALLING: i32 = 12;

pub struct RandomStrollGoal {
    wanted: [f64; 3],
    speed_modifier: f64,
    interval: i32,
    force_trigger: bool,
    check_no_action_time: bool,
    water_avoiding: Option<f32>,
    falling: bool,
}

impl RandomStrollGoal {
    pub fn new(speed_modifier: f64) -> RandomStrollGoal {
        RandomStrollGoal::with(speed_modifier, DEFAULT_INTERVAL, true)
    }

    pub fn with(speed_modifier: f64, interval: i32, check_no_action_time: bool) -> RandomStrollGoal {
        RandomStrollGoal {
            wanted: [0.0; 3],
            speed_modifier,
            interval,
            force_trigger: false,
            check_no_action_time,
            water_avoiding: None,
            falling: false,
        }
    }

    pub fn water_avoiding(speed_modifier: f64) -> RandomStrollGoal {
        RandomStrollGoal::water_avoiding_with(speed_modifier, WATER_AVOIDING_PROBABILITY)
    }

    pub fn water_avoiding_with(speed_modifier: f64, probability: f32) -> RandomStrollGoal {
        RandomStrollGoal {
            water_avoiding: Some(probability),
            ..RandomStrollGoal::new(speed_modifier)
        }
    }

    /// The Aether's `FallingRandomStrollGoal`: a stroll that also picks somewhere to land while falling, as far below
    /// as the mob may drop.
    pub fn falling(speed_modifier: f64) -> RandomStrollGoal {
        RandomStrollGoal { falling: true, ..RandomStrollGoal::water_avoiding(speed_modifier) }
    }

    pub fn trigger(&mut self) {
        self.force_trigger = true;
    }

    pub fn set_interval(&mut self, interval: i32) {
        self.interval = interval;
    }

    pub(super) fn try_start<C: MobView>(&mut self, mob: &mut C, position: impl FnOnce(&mut C) -> Option<[f64; 3]>) -> bool {
        if mob.has_controlling_passenger() {
            return false;
        }
        if !self.force_trigger {
            if self.check_no_action_time && mob.no_action_time() >= IDLE_LIMIT {
                return false;
            }
            if mob.random().next_int_bounded(reduced_tick_delay(self.interval)) != 0 {
                return false;
            }
        }
        let Some(wanted) = position(mob) else {
            return false;
        };
        self.wanted = wanted;
        self.force_trigger = false;
        true
    }

    pub(super) fn stroll_opening(&self) -> Opening {
        match u16::try_from(reduced_tick_delay(self.interval)) {
            Ok(bound) if bound > 0 && !self.force_trigger => Opening::Stroll { bound, tires: self.check_no_action_time },
            _ => Opening::Ask,
        }
    }
}

fn stroll_position<C: MobView>(water_avoiding: Option<f32>, mob: &mut C) -> Option<[f64; 3]> {
    let Some(probability) = water_avoiding else {
        return default_random_pos(mob, HORIZONTAL, VERTICAL);
    };
    if mob.in_water() {
        land_random_pos(mob, HORIZONTAL_IN_WATER, VERTICAL).or_else(|| default_random_pos(mob, HORIZONTAL, VERTICAL))
    } else if mob.random().next_float() >= probability {
        land_random_pos(mob, HORIZONTAL, VERTICAL)
    } else {
        default_random_pos(mob, HORIZONTAL, VERTICAL)
    }
}

fn falling_position<C: MobView>(mob: &mut C) -> Option<[f64; 3]> {
    let drop = mob.max_fall_distance();
    if mob.in_water() {
        land_random_pos(mob, HORIZONTAL_IN_WATER, drop).or_else(|| default_random_pos(mob, HORIZONTAL, VERTICAL))
    } else if !mob.body().on_ground() {
        land_random_pos(mob, HORIZONTAL_FALLING, drop).or_else(|| default_random_pos(mob, HORIZONTAL, VERTICAL))
    } else if mob.random().next_float() >= WATER_AVOIDING_PROBABILITY {
        land_random_pos(mob, HORIZONTAL, drop)
    } else {
        default_random_pos(mob, HORIZONTAL, VERTICAL)
    }
}

impl<C: MobView> Goal<C> for RandomStrollGoal {
    fn debug_name(&self) -> &'static str {
        if self.falling {
            "FallingRandomStrollGoal"
        } else if self.water_avoiding.is_some() { "WaterAvoidingRandomStrollGoal" } else { "RandomStrollGoal" }
    }

    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        let water_avoiding = self.water_avoiding;
        let falling = self.falling;
        self.try_start(mob, |mob| if falling { falling_position(mob) } else { stroll_position(water_avoiding, mob) })
    }

    fn opening(&self) -> Opening {
        self.stroll_opening()
    }

    fn persists(&self, around: &dyn Bystander) -> bool {
        around.holds(Fact::Walking)
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        !mob.navigation_done() && !mob.has_controlling_passenger()
    }

    fn start(&mut self, mob: &mut C) {
        mob.move_to(self.wanted, self.speed_modifier);
    }

    fn stop(&mut self, mob: &mut C) {
        mob.stop_navigation();
    }
}
