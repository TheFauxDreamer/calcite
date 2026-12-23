use calcite_random::RandomSource;

use crate::brain::behavior::{Conditions, Task};
use crate::brain::keys::{JOB_SITE, LAST_WORKED_AT_POI, LOOK_TARGET, WALK_TARGET};
use crate::brain::kinds::MemoryKind;
use crate::brain::memory::{MemoryStatus, PositionTracker, WalkTarget};

use super::poi::closer_to_center_than;
use super::view::VillagerView;

const WORK_CHECK_COOLDOWN: i64 = 300;
const WORK_DISTANCE: f64 = 1.73;
const HARVEST_TIME: i32 = 200;
const HARVEST_SPEED: f32 = 0.5;
const HARVEST_COOLDOWN: i64 = 40;
const REPLANT_DELAY: i64 = 20;
const BONEMEAL_TIME: i32 = 80;
const BONEMEAL_SESSION_GAP: i32 = 160;
const BONEMEAL_CHECK_INTERVAL: i32 = 10;
const BONEMEAL_CYCLE: i64 = 40;
const BONEMEAL_EVENT: i32 = 1505;
const BONEMEAL_EVENT_DATA: i32 = 15;
const REACH: f64 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FarmBlock {
    RipeCrop,
    GrowingCrop,
    Air { farmland_below: bool },
    Other,
}

pub trait WorkerView: VillagerView {
    fn mob_griefing(&self) -> bool;

    fn tick_count(&self) -> i32;

    fn farm_block(&self, pos: [i32; 3]) -> FarmBlock;

    fn destroy_block(&mut self, pos: [i32; 3]);

    fn has_farm_seeds(&self) -> bool;

    fn plant_seed(&mut self, pos: [i32; 3]);

    fn bone_meal_count(&self) -> i32;

    fn hold_bone_meal(&mut self, holding: bool);

    fn bone_meal_crop(&mut self, pos: [i32; 3]) -> bool;

    fn level_event(&mut self, event: i32, pos: [i32; 3], data: i32);

    fn play_work_sound(&mut self);

    fn should_restock(&mut self) -> bool;

    fn restock(&mut self);

    fn compost_at_job_site(&mut self);

    /// A mod's `useWorkstation`, for a profession whose work task it replaces.
    fn use_mod_workstation(&mut self) {}

    /// A mod's work task ending.
    fn end_mod_work(&mut self) {}
}

fn at_job_site<C: WorkerView>(mob: &C) -> bool {
    mob.memories().get(JOB_SITE).is_some_and(|at| at.dimension == mob.dimension() && closer_to_center_than(at.pos, mob.position(), WORK_DISTANCE))
}

fn look_and_walk_to<C: WorkerView>(mob: &mut C, pos: [i32; 3], look_first: bool) {
    let target = PositionTracker::Block(pos);
    let walk = WalkTarget { target, speed: HARVEST_SPEED, close_enough: 1 };
    if look_first {
        mob.memories_mut().set(LOOK_TARGET, target);
        mob.memories_mut().set(WALK_TARGET, walk);
    } else {
        mob.memories_mut().set(WALK_TARGET, walk);
        mob.memories_mut().set(LOOK_TARGET, target);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Workstation {
    Plain,
    Composter,
    /// A mod's own work at the job site (Friends & Foes' beekeeper).
    Mod,
}

pub struct WorkAtPoi {
    station: Workstation,
    last_check: i64,
}

impl WorkAtPoi {
    pub fn new() -> WorkAtPoi {
        WorkAtPoi { station: Workstation::Plain, last_check: 0 }
    }

    pub fn at_composter() -> WorkAtPoi {
        WorkAtPoi { station: Workstation::Composter, last_check: 0 }
    }

    pub fn at_mod_workstation() -> WorkAtPoi {
        WorkAtPoi { station: Workstation::Mod, last_check: 0 }
    }
}

impl Default for WorkAtPoi {
    fn default() -> WorkAtPoi {
        WorkAtPoi::new()
    }
}

const WORK_CONDITIONS: [(MemoryKind, MemoryStatus); 2] = [(MemoryKind::JobSite, MemoryStatus::ValuePresent), (MemoryKind::LookTarget, MemoryStatus::Registered)];

impl<C: WorkerView> Task<C> for WorkAtPoi {
    fn entry_condition(&self) -> &Conditions {
        &WORK_CONDITIONS
    }

    fn check_extra_start_conditions(&mut self, mob: &mut C) -> bool {
        if mob.game_time() - self.last_check < WORK_CHECK_COOLDOWN {
            return false;
        }
        if mob.level_random().next_int_bounded(2) != 0 {
            return false;
        }
        self.last_check = mob.game_time();
        at_job_site(mob)
    }

    fn start(&mut self, mob: &mut C, time: i64) {
        mob.memories_mut().set(LAST_WORKED_AT_POI, time);
        if let Some(at) = mob.memories().get(JOB_SITE).cloned() {
            mob.memories_mut().set(LOOK_TARGET, PositionTracker::Block(at.pos));
        }
        mob.play_work_sound();
        match self.station {
            Workstation::Composter => mob.compost_at_job_site(),
            Workstation::Mod => mob.use_mod_workstation(),
            Workstation::Plain => {}
        }
        if mob.should_restock() {
            mob.restock();
        }
    }

    fn can_still_use(&mut self, mob: &mut C, _time: i64) -> bool {
        at_job_site(mob)
    }

    fn stop(&mut self, mob: &mut C, _time: i64) {
        if self.station == Workstation::Mod {
            mob.end_mod_work();
        }
    }
}

#[derive(Default)]
pub struct HarvestFarmland {
    above_farmland: Option<[i32; 3]>,
    next_ok_start: i64,
    time_worked: i32,
    valid_farmland: Vec<[i32; 3]>,
}

const HARVEST_CONDITIONS: [(MemoryKind, MemoryStatus); 3] = [
    (MemoryKind::LookTarget, MemoryStatus::ValueAbsent),
    (MemoryKind::WalkTarget, MemoryStatus::ValueAbsent),
    (MemoryKind::SecondaryJobSite, MemoryStatus::ValuePresent),
];

fn harvestable(block: FarmBlock) -> bool {
    matches!(block, FarmBlock::RipeCrop | FarmBlock::Air { farmland_below: true })
}

impl HarvestFarmland {
    fn pick<C: WorkerView>(&self, mob: &mut C) -> Option<[i32; 3]> {
        if self.valid_farmland.is_empty() {
            return None;
        }
        let index = mob.level_random().next_int_bounded(self.valid_farmland.len() as i32);
        Some(self.valid_farmland[index as usize])
    }

    fn work<C: WorkerView>(&mut self, mob: &mut C, pos: [i32; 3], time: i64) {
        let block = mob.farm_block(pos);
        if block == FarmBlock::RipeCrop {
            mob.destroy_block(pos);
        }
        if block == (FarmBlock::Air { farmland_below: true }) && mob.has_farm_seeds() {
            mob.plant_seed(pos);
        }
        if block == FarmBlock::GrowingCrop {
            self.valid_farmland.retain(|&valid| valid != pos);
            self.above_farmland = self.pick(mob);
            if let Some(next) = self.above_farmland {
                self.next_ok_start = time + REPLANT_DELAY;
                look_and_walk_to(mob, next, false);
            }
        }
    }
}

impl<C: WorkerView> Task<C> for HarvestFarmland {
    fn entry_condition(&self) -> &Conditions {
        &HARVEST_CONDITIONS
    }

    fn check_extra_start_conditions(&mut self, mob: &mut C) -> bool {
        if !mob.mob_griefing() || !mob.farmer(mob.facts().profession) {
            return false;
        }
        let [x, y, z] = mob.position();
        self.valid_farmland.clear();
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let pos = [x + f64::from(dx), y + f64::from(dy), z + f64::from(dz)].map(|axis| axis.floor() as i32);
                    if harvestable(mob.farm_block(pos)) {
                        self.valid_farmland.push(pos);
                    }
                }
            }
        }
        self.above_farmland = self.pick(mob);
        self.above_farmland.is_some()
    }

    fn start(&mut self, mob: &mut C, time: i64) {
        if time > self.next_ok_start
            && let Some(pos) = self.above_farmland
        {
            look_and_walk_to(mob, pos, true);
        }
    }

    fn stop(&mut self, mob: &mut C, time: i64) {
        mob.memories_mut().erase(MemoryKind::LookTarget);
        mob.memories_mut().erase(MemoryKind::WalkTarget);
        self.time_worked = 0;
        self.next_ok_start = time + HARVEST_COOLDOWN;
    }

    fn tick(&mut self, mob: &mut C, time: i64) {
        let close = self.above_farmland.is_none_or(|pos| closer_to_center_than(pos, mob.position(), REACH));
        if !close {
            return;
        }
        if let Some(pos) = self.above_farmland
            && time > self.next_ok_start
        {
            self.work(mob, pos, time);
        }
        self.time_worked += 1;
    }

    fn can_still_use(&mut self, _mob: &mut C, _time: i64) -> bool {
        self.time_worked < HARVEST_TIME
    }
}

#[derive(Default)]
pub struct UseBonemeal {
    next_work_cycle: i64,
    last_session: i32,
    time_worked: i32,
    crop: Option<[i32; 3]>,
}

const BONEMEAL_CONDITIONS: [(MemoryKind, MemoryStatus); 2] = [(MemoryKind::LookTarget, MemoryStatus::ValueAbsent), (MemoryKind::WalkTarget, MemoryStatus::ValueAbsent)];

impl UseBonemeal {
    fn pick_next_target<C: WorkerView>(mob: &mut C) -> Option<[i32; 3]> {
        let [x, y, z] = mob.block_position();
        let mut result = None;
        let mut count = 0;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let pos = [x + dx, y + dy, z + dz];
                    if mob.farm_block(pos) == FarmBlock::GrowingCrop {
                        count += 1;
                        if mob.level_random().next_int_bounded(count) == 0 {
                            result = Some(pos);
                        }
                    }
                }
            }
        }
        result
    }

    fn target_crop<C: WorkerView>(&self, mob: &mut C) {
        if let Some(pos) = self.crop {
            look_and_walk_to(mob, pos, true);
        }
    }
}

impl<C: WorkerView> Task<C> for UseBonemeal {
    fn entry_condition(&self) -> &Conditions {
        &BONEMEAL_CONDITIONS
    }

    fn check_extra_start_conditions(&mut self, mob: &mut C) -> bool {
        let tick = mob.tick_count();
        let rested = self.last_session == 0 || self.last_session + BONEMEAL_SESSION_GAP <= tick;
        if tick % BONEMEAL_CHECK_INTERVAL != 0 || !rested {
            return false;
        }
        if mob.bone_meal_count() <= 0 {
            return false;
        }
        self.crop = UseBonemeal::pick_next_target(mob);
        self.crop.is_some()
    }

    fn can_still_use(&mut self, _mob: &mut C, _time: i64) -> bool {
        self.time_worked < BONEMEAL_TIME && self.crop.is_some()
    }

    fn start(&mut self, mob: &mut C, time: i64) {
        self.target_crop(mob);
        mob.hold_bone_meal(true);
        self.next_work_cycle = time;
        self.time_worked = 0;
    }

    fn stop(&mut self, mob: &mut C, _time: i64) {
        mob.hold_bone_meal(false);
        self.last_session = mob.tick_count();
    }

    fn tick(&mut self, mob: &mut C, time: i64) {
        let Some(pos) = self.crop else {
            return;
        };
        if time < self.next_work_cycle || !closer_to_center_than(pos, mob.position(), REACH) {
            return;
        }
        if mob.bone_meal_crop(pos) {
            mob.level_event(BONEMEAL_EVENT, pos, BONEMEAL_EVENT_DATA);
            self.crop = UseBonemeal::pick_next_target(mob);
            self.target_crop(mob);
            self.next_work_cycle = time + BONEMEAL_CYCLE;
        }
        self.time_worked += 1;
    }
}
