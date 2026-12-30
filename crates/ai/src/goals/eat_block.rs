use calcite_random::RandomSource;

use crate::controls::Controlled;
use crate::flags::{Flag, Flags};
use crate::mob::AnimalView;
use crate::opening::Opening;
use crate::selector::{Goal, adjusted_tick_delay};

const BABY_CHANCE: i32 = 50;
const ADULT_CHANCE: i32 = 1000;
const EAT_ANIMATION_TICKS: i32 = 40;
const EAT_AT_TICK: i32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grazed {
    Plant,
    Grass,
}

pub trait GrazerView: AnimalView {
    /// One in how many tries it eats, by whether it's a baby: the Aether's sheepuff tries as often as it says, vanilla's
    /// sheep twice as often, for goals are only asked every other tick.
    fn grazing_chance(&self, chance: i32) -> i32 {
        adjusted_tick_delay(false, chance)
    }

    fn edible(&self, block: [i32; 3]) -> bool;

    fn grass(&self, block: [i32; 3]) -> bool;

    fn start_eating(&mut self);

    fn graze(&mut self, block: [i32; 3], grazed: Grazed);
}

#[derive(Default)]
pub struct EatBlockGoal {
    eat_animation_tick: i32,
}

fn block_position<C: GrazerView>(mob: &C) -> [i32; 3] {
    mob.body().position().map(|axis| axis.floor() as i32)
}

fn below([x, y, z]: [i32; 3]) -> [i32; 3] {
    [x, y - 1, z]
}

impl<C: GrazerView> Goal<C> for EatBlockGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move, Flag::Look, Flag::Jump])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        let chance = if mob.age() < 0 { BABY_CHANCE } else { ADULT_CHANCE };
        let chance = mob.grazing_chance(chance);
        if mob.random().next_int_bounded(chance) != 0 {
            return false;
        }
        let block = block_position(mob);
        mob.edible(block) || mob.grass(below(block))
    }

    fn opening(&self) -> Opening {
        Opening::Roll { adult: adjusted_tick_delay(false, ADULT_CHANCE) as u16, baby: adjusted_tick_delay(false, BABY_CHANCE) as u16 }
    }

    fn can_continue_to_use(&mut self, _mob: &mut C) -> bool {
        self.eat_animation_tick > 0
    }

    fn start(&mut self, mob: &mut C) {
        self.eat_animation_tick = adjusted_tick_delay(false, EAT_ANIMATION_TICKS);
        mob.start_eating();
        mob.stop_navigation();
    }

    fn stop(&mut self, _mob: &mut C) {
        self.eat_animation_tick = 0;
    }

    fn tick(&mut self, mob: &mut C) {
        self.eat_animation_tick = (self.eat_animation_tick - 1).max(0);
        if self.eat_animation_tick != adjusted_tick_delay(false, EAT_AT_TICK) {
            return;
        }
        let block = block_position(mob);
        if mob.edible(block) {
            mob.graze(block, Grazed::Plant);
        } else if mob.grass(below(block)) {
            mob.graze(below(block), Grazed::Grass);
        }
    }
}
