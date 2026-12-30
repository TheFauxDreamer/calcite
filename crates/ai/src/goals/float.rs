use calcite_random::RandomSource;

use crate::flags::{Flag, Flags};
use crate::controls::MoveStyle;
use crate::mob::{Fluid, MobView};
use crate::opening::{Fact, Opening};
use crate::selector::Goal;

const JUMP_CHANCE: f32 = 0.8;

pub struct FloatGoal {
    fluid: Fluid,
    unless_still: bool,
}

impl FloatGoal {
    pub fn new() -> FloatGoal {
        FloatGoal { fluid: Fluid::Floatable, unless_still: false }
    }

    pub fn in_fluid(fluid: Fluid) -> FloatGoal {
        FloatGoal { fluid, unless_still: false }
    }

    pub fn unless_still() -> FloatGoal {
        FloatGoal { fluid: Fluid::Floatable, unless_still: true }
    }
}

impl Default for FloatGoal {
    fn default() -> FloatGoal {
        FloatGoal::new()
    }
}

impl<C: MobView> Goal<C> for FloatGoal {
    fn debug_name(&self) -> &'static str {
        if self.unless_still { "HappyGhastFloatGoal" } else { "FloatGoal" }
    }

    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Jump])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        if self.unless_still && matches!(mob.controls().movement.style, MoveStyle::Ghast { stopped: true, .. }) {
            return false;
        }
        mob.fluid_height(self.fluid) > mob.fluid_jump_threshold() || mob.in_lava()
    }

    fn opening(&self) -> Opening {
        Opening::When(Fact::Afloat)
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
