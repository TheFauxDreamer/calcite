use crate::combat::CombatView;
use crate::flags::{Flag, Flags};
use crate::opening::{Fact, Opening};
use crate::selector::Goal;

const START_DISTANCE_SQUARED: f64 = 9.0;
const GIVE_UP_DISTANCE_SQUARED: f64 = 49.0;
const SWELLING: i32 = 1;
const SHRINKING: i32 = -1;

pub trait SwellerView: CombatView {
    fn swell_dir(&self) -> i32;

    fn set_swell_dir(&mut self, dir: i32);

    fn dead_or_dying(&self, target: i32) -> bool;
}

#[derive(Default)]
pub struct SwellGoal {
    target: Option<i32>,
}

impl<C: SwellerView> Goal<C> for SwellGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        if mob.swell_dir() > 0 {
            return true;
        }
        let Some(target) = mob.target().and_then(|id| mob.glimpse(id)) else {
            return false;
        };
        !mob.dead_or_dying(target.id) && mob.distance_to_sqr(target.position) < START_DISTANCE_SQUARED
    }

    fn opening(&self) -> Opening {
        Opening::When(Fact::Swelling)
    }

    fn start(&mut self, mob: &mut C) {
        mob.stop_navigation();
        self.target = mob.target();
    }

    fn stop(&mut self, _mob: &mut C) {
        self.target = None;
    }

    fn held_entity(&self) -> Option<i32> {
        self.target
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &mut C) {
        let Some(target) = self.target.and_then(|id| mob.glimpse(id)).filter(|target| !mob.dead_or_dying(target.id)) else {
            mob.set_swell_dir(SHRINKING);
            return;
        };
        if mob.distance_to_sqr(target.position) > GIVE_UP_DISTANCE_SQUARED || !mob.has_line_of_sight(&target) {
            mob.set_swell_dir(SHRINKING);
        } else {
            mob.set_swell_dir(SWELLING);
        }
    }
}
