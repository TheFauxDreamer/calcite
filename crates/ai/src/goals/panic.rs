use super::random_pos::default_random_pos;
use crate::flags::{Flag, Flags};
use crate::mob::MobView;
use crate::opening::{Bystander, Fact, Opening};
use crate::selector::Goal;

const WATER_SEARCH: i32 = 5;
const HORIZONTAL: i32 = 5;
const VERTICAL: i32 = 4;

pub struct PanicGoal {
    speed_modifier: f64,
    position: [f64; 3],
    running: bool,
}

impl PanicGoal {
    pub fn new(speed_modifier: f64) -> PanicGoal {
        PanicGoal {
            speed_modifier,
            position: [0.0; 3],
            running: false,
        }
    }

    pub fn is_running(&self) -> bool {
        self.running
    }
}

impl<C: MobView> Goal<C> for PanicGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        if !mob.hurt_by_panic_cause() {
            return false;
        }
        if mob.on_fire()
            && let Some(water) = mob.water_nearby(WATER_SEARCH)
        {
            self.position = water.map(f64::from);
            return true;
        }
        match default_random_pos(mob, HORIZONTAL, VERTICAL) {
            Some(position) => {
                self.position = position;
                true
            }
            None => false,
        }
    }

    fn opening(&self) -> Opening {
        Opening::When(Fact::Panicked)
    }

    fn persists(&self, around: &dyn Bystander) -> bool {
        around.holds(Fact::Walking)
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        !mob.navigation_done()
    }

    fn start(&mut self, mob: &mut C) {
        mob.move_to(self.position, self.speed_modifier);
        self.running = true;
    }

    fn stop(&mut self, _mob: &mut C) {
        self.running = false;
    }

    fn panics(&self) -> bool {
        true
    }
}
