//! The goals of Better End's dragonfly and silk moth.

use calcite_random::RandomSource;

use super::flying::flying_position;
use super::random_pos::{air_and_water_pos, hover_pos};
use crate::controls::Controlled;
use crate::flags::{Flag, Flags};
use crate::mob::MobView;
use crate::rotation::tick_start_view_vector;
use crate::selector::Goal;

const SPEED: f64 = 1.0;
const REACH: i32 = 1;
const WANDER_ONE_IN: i32 = 10;
const NEAR: [i32; 2] = [8, 7];
const FAR: [i32; 2] = [16, 7];
const HOVER: [i32; 2] = [3, 1];
const AIR: [i32; 2] = [8, 4];
const AIR_HEIGHT: i32 = -2;
const QUARTER_TURN: f64 = std::f32::consts::FRAC_PI_2 as f64;
const FULL_TURN: f64 = std::f32::consts::TAU as f64;
const FAR_TRIES: usize = 8;
/// How far down a dragonfly looks, how high up it comes down, and which share of the way.
const HEIGHT_SEEN: i32 = 16;
const HIGH: i32 = 5;
const DESCENT: f64 = 0.5;
const VOID_SEEN: i32 = 128;
const VOID: i32 = 100;
const HOME_ONE_IN: i32 = 8;
const HOME_RANGE_SQR: f64 = 16384.0;
const HOME_NEAR_SQR: f64 = 16.0;
const DRIFT: f64 = 2.0;
const DOORSTEP: f64 = 1.0;
const FULL: i32 = 3;
const HIVE_FILL_SPREAD: i32 = 2;

/// Whether blocks are air.
pub trait AirView: MobView {
    fn is_empty_block(&self, block: [i32; 3]) -> bool;
}

pub trait EndFlierView: AirView {
    /// `navigation.moveTo(navigation.createPath(block, reach), speed)`.
    fn travel_to(&mut self, block: [i32; 3], reach: i32, speed: f64);
}

/// `BlocksHelper.downRay`: how many blocks of air there are below one, up to one less than the most.
pub fn down_ray<C: AirView>(mob: &C, [x, y, z]: [i32; 3], most: i32) -> i32 {
    (1..most).take_while(|down| mob.is_empty_block([x, y - down, z])).count() as i32
}

/// A position as the mods cast one to a block, towards zero.
fn cast(position: [f64; 3]) -> [i32; 3] {
    position.map(|axis| axis as i32)
}

fn in_void<C: AirView>(mob: &C, position: [f64; 3]) -> bool {
    down_ray(mob, cast(position), VOID_SEEN) > VOID
}

pub struct DragonflyWanderGoal;

fn dragonfly_destination<C: AirView>(mob: &mut C) -> Option<[f64; 3]> {
    let here = mob.body().block_position();
    let height = down_ray(mob, here, HEIGHT_SEEN);
    let [x, _, z] = tick_start_view_vector(mob.body());
    let Some(mut position) = hover_pos(mob, NEAR, [x, z], QUARTER_TURN, HOVER) else {
        return air_and_water_pos(mob, AIR, AIR_HEIGHT, [x, z], QUARTER_TURN);
    };
    if in_void(mob, position) {
        return (0..FAR_TRIES).find_map(|_| hover_pos(mob, FAR, [x, z], FULL_TURN, HOVER).filter(|position| !in_void(mob, *position)));
    }
    if height > HIGH && position[1] >= f64::from(here[1]) {
        position[1] -= f64::from(height) * DESCENT;
    }
    Some(position)
}

impl<C: EndFlierView> Goal<C> for DragonflyWanderGoal {
    fn debug_name(&self) -> &'static str {
        "WanderAroundGoal"
    }

    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        mob.navigation_done() && mob.random().next_int_bounded(WANDER_ONE_IN) == 0
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        !mob.navigation_done()
    }

    fn start(&mut self, mob: &mut C) {
        if let Some(position) = dragonfly_destination(mob) {
            mob.travel_to(cast(position), REACH, SPEED);
        }
    }
}

/// A silk moth's home as its block has it.
#[derive(Clone, Copy, Debug)]
pub struct SilkHome {
    /// The block in front of it.
    pub entrance: [i32; 3],
    pub fullness: i32,
    /// Whether it is a built hive, not a nest that grew.
    pub built: bool,
}

pub trait SilkMothView: EndFlierView {
    /// Where the moth's hive is, if it has one in this level.
    fn hive(&self) -> Option<[i32; 3]>;

    fn forget_hive(&mut self);

    fn silk_home(&self, block: [i32; 3]) -> Option<SilkHome>;

    fn fill_silk_home(&mut self, block: [i32; 3], fullness: i32);

    /// The moth is in: it is gone, with a sound at the entrance.
    fn enter_silk_home(&mut self, entrance: [i32; 3]);
}

fn hive_distance_sqr<C: SilkMothView>(mob: &C, hive: [i32; 3]) -> f64 {
    mob.distance_to_sqr(hive.map(f64::from))
}

#[derive(Default)]
pub struct ReturnToHiveGoal {
    entrance: Option<[i32; 3]>,
}

impl<C: SilkMothView> Goal<C> for ReturnToHiveGoal {
    fn debug_name(&self) -> &'static str {
        "ReturnToHiveGoal"
    }

    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        let Some(hive) = mob.hive() else {
            return false;
        };
        mob.navigation_done() && mob.random().next_int_bounded(HOME_ONE_IN) == 0 && hive_distance_sqr(mob, hive) < HOME_RANGE_SQR
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        !mob.navigation_done() && self.entrance.is_some_and(|entrance| mob.is_empty_block(entrance)) && mob.hive().is_some_and(|hive| mob.silk_home(hive).is_some())
    }

    fn start(&mut self, mob: &mut C) {
        let Some(home) = mob.hive().and_then(|hive| mob.silk_home(hive)) else {
            mob.forget_hive();
            return;
        };
        self.entrance = Some(home.entrance);
        mob.travel_to(home.entrance, REACH, SPEED);
    }

    fn tick(&mut self, mob: &mut C) {
        let Some(entrance) = self.entrance else {
            return;
        };
        let position = mob.body().position();
        let [dx, dy, dz] = [0, 1, 2].map(|axis| (f64::from(entrance[axis]) - position[axis]).abs());
        if dx + dy + dz >= DOORSTEP {
            return;
        }
        let Some(hive) = mob.hive() else {
            return;
        };
        let Some(home) = mob.silk_home(hive) else {
            mob.forget_hive();
            return;
        };
        if home.fullness < FULL && (home.built || mob.random().next_boolean()) {
            let more = if home.built { 1 + mob.random().next_int_bounded(HIVE_FILL_SPREAD) } else { 1 };
            mob.fill_silk_home(hive, (home.fullness + more).min(FULL));
        }
        mob.enter_silk_home(entrance);
    }
}

pub struct SilkMothWanderGoal;

impl<C: SilkMothView> Goal<C> for SilkMothWanderGoal {
    fn debug_name(&self) -> &'static str {
        "WanderAroundGoal"
    }

    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        mob.navigation_done() && mob.random().next_int_bounded(WANDER_ONE_IN) == 0
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        !mob.navigation_done()
    }

    fn start(&mut self, mob: &mut C) {
        let away = mob.hive().is_some_and(|hive| hive_distance_sqr(mob, hive) > HOME_NEAR_SQR);
        let destination = if away {
            let [x, y, z] = mob.body().position();
            let dx = mob.random().next_gaussian() * DRIFT;
            let dz = mob.random().next_gaussian() * DRIFT;
            Some([x + dx, y, z + dz])
        } else {
            flying_position(mob)
        };
        if let Some(position) = destination {
            mob.travel_to(cast(position), REACH, SPEED);
        }
    }
}
