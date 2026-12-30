use calcite_random::RandomSource;

use crate::combat::CombatView;
use crate::controls::Controlled;
use crate::flags::{Flag, Flags};
use crate::opening::{Bystander, Fact, Opening};
use crate::selector::Goal;

const HIDE_TRIES: i32 = 10;
const HIDE_HORIZONTAL: i32 = 20;
const HIDE_VERTICAL: i32 = 6;

pub trait SunView: CombatView {
    fn head_empty(&self) -> bool;

    fn set_avoid_sun(&mut self, avoid: bool);

    fn can_see_sky(&self, block: [i32; 3]) -> bool;
}

#[derive(Default)]
pub struct RestrictSunGoal;

impl<C: SunView> Goal<C> for RestrictSunGoal {
    fn flags(&self) -> Flags {
        Flags::default()
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        mob.bright_outside() && mob.head_empty() && mob.ground_navigation()
    }

    fn opening(&self) -> Opening {
        Opening::When(Fact::SunOnHead)
    }

    fn persists(&self, around: &dyn Bystander) -> bool {
        around.holds(Fact::SunOnHead)
    }

    fn start(&mut self, mob: &mut C) {
        if mob.ground_navigation() {
            mob.set_avoid_sun(true);
        }
    }

    fn stop(&mut self, mob: &mut C) {
        if mob.ground_navigation() {
            mob.set_avoid_sun(false);
        }
    }
}

pub struct FleeSunGoal {
    wanted: [f64; 3],
    speed_modifier: f64,
}

impl FleeSunGoal {
    pub fn new(speed_modifier: f64) -> FleeSunGoal {
        FleeSunGoal { wanted: [0.0; 3], speed_modifier }
    }

    pub(crate) fn hide_pos<C: SunView>(mob: &mut C) -> Option<[f64; 3]> {
        let [x, y, z] = mob.body().block_position();
        for _ in 0..HIDE_TRIES {
            let dx = mob.random().next_int_bounded(HIDE_HORIZONTAL) - HIDE_HORIZONTAL / 2;
            let dy = mob.random().next_int_bounded(HIDE_VERTICAL) - HIDE_VERTICAL / 2;
            let dz = mob.random().next_int_bounded(HIDE_HORIZONTAL) - HIDE_HORIZONTAL / 2;
            let block = [x + dx, y + dy, z + dz];
            if !mob.can_see_sky(block) && mob.walk_target_value(block) < 0.0 {
                return Some([f64::from(block[0]) + 0.5, f64::from(block[1]), f64::from(block[2]) + 0.5]);
            }
        }
        None
    }
}

impl<C: SunView> Goal<C> for FleeSunGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        if mob.target().is_some() || !mob.bright_outside() || !mob.on_fire() || !mob.can_see_sky(mob.body().block_position()) || !mob.head_empty() {
            return false;
        }
        let Some(wanted) = FleeSunGoal::hide_pos(mob) else {
            return false;
        };
        self.wanted = wanted;
        true
    }

    fn opening(&self) -> Opening {
        Opening::When(Fact::Burning)
    }

    fn persists(&self, around: &dyn Bystander) -> bool {
        around.holds(Fact::Walking)
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        !mob.navigation_done()
    }

    fn start(&mut self, mob: &mut C) {
        mob.move_to(self.wanted, self.speed_modifier);
    }
}
