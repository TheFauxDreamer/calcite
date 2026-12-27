use calcite_random::RandomSource;

use super::{BeeView, base_can_use, closer_than, hive_valid};
use crate::controls::Controlled;
use crate::flags::{Flag, Flags};
use crate::goals::random_pos::{air_and_water_pos, hover_pos};
use crate::rotation::view_vector;
use crate::selector::{Goal, adjusted_tick_delay};

const MAX_CROPS_GROWABLE: i32 = 10;
const SKIP_GROWING_CHANCE: f32 = 0.3;
const GROW_CHANCE: i32 = 30;
const WANDER_CHANCE: i32 = 10;
const WANDER_XZ: i32 = 8;
const HOVER_Y: i32 = 7;
const AIR_Y: i32 = 4;
const AIR_FLYING_HEIGHT: i32 = -2;
const HOVER_MAX: i32 = 3;
const HOVER_MIN: i32 = 1;
const WIDE_SPREAD: f64 = std::f32::consts::FRAC_PI_2 as f64;
const TOO_FAR_DISTANCE: i32 = 48;
const RESTRICTED_REDUCTION: i32 = 24;
const DEFAULT_REDUCTION: i32 = 16;
const NORMALIZE_EPSILON: f64 = 1.0e-5f32 as f64;
const WANDER_SPEED: f64 = 1.0;

pub struct BeeGrowCropGoal;

/// The Aether's `BeeGrowBerryBushGoal`: a second go, for berry bush stems alone.
pub struct BeeGrowBerryBushGoal;

fn grow_below<C: BeeView>(mob: &mut C, grow: fn(&mut C, [i32; 3]) -> bool) {
    if mob.random().next_int_bounded(adjusted_tick_delay(false, GROW_CHANCE)) != 0 {
        return;
    }
    for depth in 1..=2 {
        let [x, y, z] = mob.body().block_position();
        if grow(mob, [x, y - depth, z]) {
            mob.bee_mut().crops_grown_since_pollination += 1;
        }
    }
}

impl<C: BeeView> Goal<C> for BeeGrowBerryBushGoal {
    fn flags(&self) -> Flags {
        Flags::NONE
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        base_can_use(mob, grows_crops)
    }

    fn tick(&mut self, mob: &mut C) {
        grow_below(mob, C::grow_berry_bush);
    }
}

fn grows_crops<C: BeeView>(mob: &mut C) -> bool {
    if mob.bee().crops_grown_since_pollination >= MAX_CROPS_GROWABLE {
        return false;
    }
    if mob.random().next_float() < SKIP_GROWING_CHANCE {
        return false;
    }
    mob.has_nectar() && hive_valid(mob)
}

impl<C: BeeView> Goal<C> for BeeGrowCropGoal {
    fn flags(&self) -> Flags {
        Flags::NONE
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        base_can_use(mob, grows_crops)
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        base_can_use(mob, grows_crops)
    }

    fn tick(&mut self, mob: &mut C) {
        grow_below(mob, C::grow_crop);
    }
}

pub struct BeeWanderGoal;

fn normalize([x, y, z]: [f64; 3]) -> [f64; 3] {
    let length = (x * x + y * y + z * z).sqrt();
    if length < NORMALIZE_EPSILON { [0.0; 3] } else { [x / length, y / length, z / length] }
}

fn wander_threshold<C: BeeView>(mob: &C) -> i32 {
    let reduction = if mob.bee().hive_pos.is_none() && mob.bee().saved_flower_pos.is_none() { DEFAULT_REDUCTION } else { RESTRICTED_REDUCTION };
    TOO_FAR_DISTANCE - reduction
}

fn wander_direction<C: BeeView>(mob: &C) -> [f64; 3] {
    match mob.bee().hive_pos {
        Some(hive) if hive_valid(mob) && !closer_than(mob, hive, wander_threshold(mob)) => {
            let [x, y, z] = mob.body().position();
            normalize([f64::from(hive[0]) + 0.5 - x, f64::from(hive[1]) + 0.5 - y, f64::from(hive[2]) + 0.5 - z])
        }
        _ => {
            let [x_rot_o, y_head_rot_o] = mob.body().old_view_rotation();
            view_vector(x_rot_o, y_head_rot_o)
        }
    }
}

fn find_pos<C: BeeView>(mob: &mut C) -> Option<[f64; 3]> {
    let [x, _, z] = wander_direction(mob);
    hover_pos(mob, [WANDER_XZ, HOVER_Y], [x, z], WIDE_SPREAD, [HOVER_MAX, HOVER_MIN])
        .or_else(|| air_and_water_pos(mob, [WANDER_XZ, AIR_Y], AIR_FLYING_HEIGHT, [x, z], WIDE_SPREAD))
}

impl<C: BeeView> Goal<C> for BeeWanderGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        mob.navigation_done() && mob.random().next_int_bounded(WANDER_CHANCE) == 0
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        mob.navigation_in_progress()
    }

    fn start(&mut self, mob: &mut C) {
        if let Some(target) = find_pos(mob) {
            mob.move_to_block(target.map(|axis| axis.floor() as i32), 1, WANDER_SPEED);
        }
    }
}
