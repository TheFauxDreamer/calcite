use calcite_random::RandomSource;

use crate::controls::Controlled;
use crate::flags::{Flag, Flags};
use crate::goals::door::{DoorInteract, DoorView};
use crate::goals::raid::RaiderView;
use crate::opening::{Fact, Opening};
use crate::selector::{Goal, reduced_tick_delay};

const BREAK_REACH: f64 = 2.0;
const MIN_BREAK_TICKS: i32 = 240;
const SOUND_CHANCE: i32 = 20;
const PROGRESS_STAGES: f32 = 10.0;
const NO_PROGRESS: i32 = -1;
const HARD: u8 = 3;
const NORMAL: u8 = 2;
const VINDICATOR_CHANCE: i32 = 10;

pub trait DoorBreakerView: DoorView {
    fn griefing(&self) -> bool;

    fn difficulty(&self) -> u8;

    fn swinging(&self) -> bool;

    fn knock_on_door(&mut self, door: [i32; 3], swing: bool);

    fn door_progress(&mut self, door: [i32; 3], progress: i32);

    fn break_door(&mut self, door: [i32; 3]);
}

pub struct BreakDoorGoal {
    door: DoorInteract,
    break_time: i32,
    last_progress: i32,
    door_break_time: i32,
    min_difficulty: u8,
}

impl BreakDoorGoal {
    pub fn new() -> BreakDoorGoal {
        BreakDoorGoal {
            door: DoorInteract::new(),
            break_time: 0,
            last_progress: NO_PROGRESS,
            door_break_time: 0,
            min_difficulty: HARD,
        }
    }

    pub fn from_normal() -> BreakDoorGoal {
        BreakDoorGoal { min_difficulty: NORMAL, ..BreakDoorGoal::new() }
    }

    fn break_ticks(&self) -> i32 {
        self.door_break_time.max(MIN_BREAK_TICKS)
    }

    fn valid_difficulty<C: DoorBreakerView>(&self, mob: &C) -> bool {
        mob.difficulty() >= self.min_difficulty
    }
}

impl Default for BreakDoorGoal {
    fn default() -> BreakDoorGoal {
        BreakDoorGoal::new()
    }
}

impl<C: DoorBreakerView> Goal<C> for BreakDoorGoal {
    fn flags(&self) -> Flags {
        Flags::NONE
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        self.door.find(mob) && mob.griefing() && self.valid_difficulty(mob) && !self.door.is_open(mob)
    }

    fn opening(&self) -> Opening {
        Opening::When(Fact::Walled)
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        let [x, y, z] = mob.body().position();
        let (dx, dy, dz) = (f64::from(self.door.door[0]) + 0.5 - x, f64::from(self.door.door[1]) + 0.5 - y, f64::from(self.door.door[2]) + 0.5 - z);
        self.break_time <= self.break_ticks()
            && !self.door.is_open(mob)
            && dx * dx + dy * dy + dz * dz < BREAK_REACH * BREAK_REACH
            && self.valid_difficulty(mob)
    }

    fn start(&mut self, _mob: &mut C) {
        self.break_time = 0;
    }

    fn stop(&mut self, mob: &mut C) {
        mob.door_progress(self.door.door, NO_PROGRESS);
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn breaks_doors(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &mut C) {
        if mob.random().next_int_bounded(SOUND_CHANCE) == 0 {
            let swing = !mob.swinging();
            mob.knock_on_door(self.door.door, swing);
        }
        self.break_time += 1;
        let progress = (self.break_time as f32 / self.break_ticks() as f32 * PROGRESS_STAGES) as i32;
        if progress != self.last_progress {
            mob.door_progress(self.door.door, progress);
            self.last_progress = progress;
        }
        if self.break_time == self.break_ticks() && self.valid_difficulty(mob) {
            mob.break_door(self.door.door);
        }
    }
}

pub struct VindicatorBreakDoorGoal {
    door: BreakDoorGoal,
}

impl Default for VindicatorBreakDoorGoal {
    fn default() -> VindicatorBreakDoorGoal {
        VindicatorBreakDoorGoal { door: BreakDoorGoal::from_normal() }
    }
}

impl<C: DoorBreakerView + RaiderView> Goal<C> for VindicatorBreakDoorGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        mob.has_active_raid() && mob.random().next_int_bounded(reduced_tick_delay(VINDICATOR_CHANCE)) == 0 && Goal::<C>::can_use(&mut self.door, mob)
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        mob.has_active_raid() && Goal::<C>::can_continue_to_use(&mut self.door, mob)
    }

    fn start(&mut self, mob: &mut C) {
        Goal::<C>::start(&mut self.door, mob);
        mob.set_no_action_time(0);
    }

    fn stop(&mut self, mob: &mut C) {
        Goal::<C>::stop(&mut self.door, mob);
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn breaks_doors(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &mut C) {
        Goal::<C>::tick(&mut self.door, mob);
    }
}
