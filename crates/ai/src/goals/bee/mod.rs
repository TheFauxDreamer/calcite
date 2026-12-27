mod fight;
mod flower;
mod hive;
mod wander;

pub use fight::{BeeAttackGoal, BeeBecomeAngryTargetGoal, BeeHurtByOtherGoal};
pub use flower::{BeeGoToKnownFlowerGoal, BeePollinateGoal, ValidateFlowerGoal};
pub use hive::{BeeEnterHiveGoal, BeeGoToHiveGoal, BeeLocateHiveGoal, ValidateHiveGoal};
pub use wander::{BeeGrowBerryBushGoal, BeeGrowCropGoal, BeeWanderGoal};

use calcite_random::RandomSource;

use super::random_pos::air_pos_towards;
use crate::combat::CombatView;
use crate::controls::Controlled;
use crate::mob::{AnimalView, MobView};

const TOO_FAR_DISTANCE: i32 = 48;
const TIRED_OF_LOOKING: i32 = 3600;
const HIVE_COOLDOWN: i32 = 200;
const MIN_FLOWER_RETRY: i32 = 20;
const MAX_FLOWER_RETRY: i32 = 60;
const MIN_VALIDATE_COOLDOWN: i32 = 20;
const MAX_VALIDATE_COOLDOWN: i32 = 40;
const NEAR_TARGET: i32 = 15;
const FAR_XZ: i32 = 6;
const FAR_Y: i32 = 8;
const HIGH_ABOVE: i32 = 2;
const Y_ADJUST: i32 = 4;
const NARROW_SPREAD: f64 = (std::f64::consts::PI / 10.0) as f32 as f64;
const RANDOM_PATH_NODES: f32 = 0.5;
const RANDOM_PATH_SPEED: f64 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hive {
    pub full: bool,
    pub near_fire: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathGlance {
    pub nodes: Vec<[i32; 3]>,
    pub target: [i32; 3],
    pub can_reach: bool,
    pub done: bool,
}

#[derive(Clone, Debug, Default)]
pub struct BeeMind {
    pub hive_pos: Option<[i32; 3]>,
    pub saved_flower_pos: Option<[i32; 3]>,
    pub ticks_without_nectar: i32,
    pub stay_out_of_hive_countdown: i32,
    pub crops_grown_since_pollination: i32,
    pub hive_cooldown: i32,
    pub flower_cooldown: i32,
    pub pollinating: bool,
    pub blacklisted_hives: Vec<[i32; 3]>,
    pub hive_travelling_ticks: i32,
    pub flower_travelling_ticks: i32,
    pub validate_hive_cooldown: i32,
    pub validate_flower_cooldown: i32,
    pub under_water_ticks: i32,
    pub time_since_sting: i32,
    pub drowning: bool,
    pub dying: bool,
    pub entering_hive: Option<([i32; 3], Option<[i32; 3]>)>,
    /// Set when the bee is hurt, for a goal a mod adds that ends then (Friends & Foes' moobloom pollination).
    pub hurt_since_check: bool,
}

impl BeeMind {
    pub fn travelling_ticks(&self) -> i32 {
        self.hive_travelling_ticks.max(self.flower_travelling_ticks)
    }

    pub fn constructed(&mut self, random: &mut impl RandomSource) {
        self.validate_hive_cooldown = random.next_int_between_inclusive(MIN_VALIDATE_COOLDOWN, MAX_VALIDATE_COOLDOWN);
        self.validate_flower_cooldown = random.next_int_between_inclusive(MIN_VALIDATE_COOLDOWN, MAX_VALIDATE_COOLDOWN);
        self.flower_cooldown = flower_retry(random);
    }

    pub fn drop_hive(&mut self) {
        self.hive_pos = None;
        self.hive_cooldown = HIVE_COOLDOWN;
    }

    pub fn drop_flower(&mut self, random: &mut impl RandomSource) {
        self.saved_flower_pos = None;
        self.flower_cooldown = flower_retry(random);
    }

    pub fn count_down(&mut self) {
        for counter in [&mut self.stay_out_of_hive_countdown, &mut self.hive_cooldown, &mut self.flower_cooldown] {
            if *counter > 0 {
                *counter -= 1;
            }
        }
    }

    pub fn tired_of_looking_for_nectar(&self) -> bool {
        self.ticks_without_nectar > TIRED_OF_LOOKING
    }
}

pub fn flower_retry(random: &mut impl RandomSource) -> i32 {
    random.next_int_between_inclusive(MIN_FLOWER_RETRY, MAX_FLOWER_RETRY)
}

pub trait BeeView: AnimalView + CombatView {
    fn bee(&self) -> &BeeMind;

    fn bee_mut(&mut self) -> &mut BeeMind;

    fn bee_angry(&self) -> bool;

    fn has_nectar(&self) -> bool;

    fn set_has_nectar(&mut self, nectar: bool);

    fn has_stung(&self) -> bool;

    fn raining(&self) -> bool;

    fn bees_stay_in_hive(&self) -> bool;

    fn hive_at(&self, block: [i32; 3]) -> Option<Hive>;

    fn is_beehive(&self, block: [i32; 3]) -> bool;

    fn bee_homes(&self, radius: i32) -> Vec<[i32; 3]>;

    fn enter_hive(&mut self, hive: [i32; 3]);

    fn bee_flowers(&self, radius: i32) -> Vec<[i32; 3]>;

    fn attracts_bees(&self, block: [i32; 3]) -> bool;

    fn loaded(&self, block: [i32; 3]) -> bool;

    fn navigation_in_progress(&self) -> bool;

    fn path_glance(&self) -> Option<PathGlance>;

    fn create_path_reaches(&mut self, block: [i32; 3], reach: i32) -> bool;

    fn move_to_block(&mut self, block: [i32; 3], reach: i32, speed: f64) -> bool;

    fn set_max_visited_nodes_multiplier(&mut self, multiplier: f32);

    fn reset_max_visited_nodes_multiplier(&mut self);

    fn grow_crop(&mut self, block: [i32; 3]) -> bool;

    /// Whether a berry bush of The Aether's grew from its stem there.
    fn grow_berry_bush(&mut self, _block: [i32; 3]) -> bool {
        false
    }

    fn pollinate_sound(&mut self);
}

pub fn closer_than<C: MobView>(mob: &C, block: [i32; 3], distance: i32) -> bool {
    let here = mob.body().block_position();
    let [dx, dy, dz] = [0, 1, 2].map(|axis| f64::from(block[axis]) - f64::from(here[axis]));
    dx * dx + dy * dy + dz * dz < f64::from(distance) * f64::from(distance)
}

pub fn too_far<C: MobView>(mob: &C, block: [i32; 3]) -> bool {
    !closer_than(mob, block, TOO_FAR_DISTANCE)
}

pub fn beehive<C: BeeView>(mob: &C) -> Option<Hive> {
    let hive = mob.bee().hive_pos?;
    if too_far(mob, hive) { None } else { mob.hive_at(hive) }
}

pub fn hive_valid<C: BeeView>(mob: &C) -> bool {
    beehive(mob).is_some()
}

pub fn wants_to_enter_hive<C: BeeView>(mob: &C) -> bool {
    let bee = mob.bee();
    if bee.stay_out_of_hive_countdown > 0 || bee.pollinating || mob.has_stung() || mob.target().is_some() {
        return false;
    }
    let wants = mob.has_nectar() || bee.tired_of_looking_for_nectar() || mob.bees_stay_in_hive();
    wants && !beehive(mob).is_some_and(|hive| hive.near_fire)
}

pub fn bottom_center([x, y, z]: [i32; 3]) -> [f64; 3] {
    [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5]
}

pub fn pathfind_randomly_towards<C: BeeView>(mob: &mut C, block: [i32; 3]) {
    let target = bottom_center(block);
    let here = mob.body().block_position();
    let y_delta = target[1] as i32 - here[1];
    let y_adjust = if y_delta > HIGH_ABOVE {
        Y_ADJUST
    } else if y_delta < -HIGH_ABOVE {
        -Y_ADJUST
    } else {
        0
    };
    let distance = (0..3).map(|axis| (here[axis] - block[axis]).abs()).sum::<i32>();
    let (xz, y) = if distance < NEAR_TARGET { (distance / 2, distance / 2) } else { (FAR_XZ, FAR_Y) };
    if let Some(next) = air_pos_towards(mob, [xz, y], y_adjust, target, NARROW_SPREAD) {
        mob.set_max_visited_nodes_multiplier(RANDOM_PATH_NODES);
        mob.move_to(next, RANDOM_PATH_SPEED);
    }
}

pub fn base_can_use<C: BeeView>(mob: &mut C, can: impl FnOnce(&mut C) -> bool) -> bool {
    can(mob) && !mob.bee_angry()
}
