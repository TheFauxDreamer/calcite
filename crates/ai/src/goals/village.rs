use calcite_random::{LegacyRandom, RandomSource};

use super::random_pos::{land_pos_towards, land_random_pos, land_random_pos_weighted, pos_towards};
use super::stroll::RandomStrollGoal;
use crate::controls::Controlled;
use crate::flags::{Flag, Flags};
use crate::mob::MobView;
use crate::opening::{Bystander, Opening};
use crate::selector::{Goal, reduced_tick_delay};

const SECTION_SHIFT: i32 = 4;
const SECTION_CENTER: i32 = 8;
const VILLAGE_SECTIONS: i32 = 1;
const NEAR_VILLAGE_SECTIONS: i32 = 6;
const STROLL_HORIZONTAL: i32 = 10;
const STROLL_VERTICAL: i32 = 7;
const WANDER_HORIZONTAL: i32 = 15;
const POI_RADIUS: i32 = 10;
const SECTION_POI_RADIUS: i32 = 8;
const SECTION_SCAN_RADIUS: i32 = 2;
const VILLAGER_SCAN: f64 = 32.0;
const TOWARDS_ANYWHERE: f32 = 0.3;
const TOWARDS_VILLAGER: f32 = 0.7;
const SPREAD: f64 = std::f32::consts::FRAC_PI_2 as f64;
const GOLEM_INTERVAL: i32 = 240;
const BACK_INTERVAL: i32 = 10;
const VISITED_LIMIT: usize = 15;
const STROLL_DISTANCE: f64 = 10.0;
const STROLL_PULL: f64 = 0.4;
const RANDOM_SPAN: i32 = 16;
const RANDOM_REACH: i32 = 8;
const STROLL_SPEED: f64 = 1.0;
const CENTER: f64 = 0.5;
const NORMALIZE_MIN: f64 = 1.0e-5_f32 as f64;

pub trait VillageView: MobView {
    fn sections_to_village(&mut self, section: [i32; 3]) -> i32;

    fn level_random(&mut self) -> &mut LegacyRandom;

    fn occupied_pois(&mut self, center: [i32; 3], radius: i32) -> Vec<[i32; 3]>;

    fn village_pois(&mut self, center: [i32; 3], radius: i32) -> Vec<[i32; 3]>;

    fn surface(&self, x: i32, z: i32) -> i32;

    fn villagers_wanting_golem(&self, inflate: f64) -> Vec<[f64; 3]>;

    fn set_can_open_doors(&mut self, open: bool);

    fn create_path_to_block(&mut self, block: [i32; 3], accuracy: i32) -> Option<Vec<[i32; 3]>>;

    fn follow_block_path(&mut self, speed: f64);

    fn navigation_target(&self) -> Option<[i32; 3]>;

    fn width(&self) -> f32;

    fn is_wooden_door_at(&self, block: [i32; 3]) -> bool;
}

pub trait VillageWalkerView: VillageView {
    fn can_deal_with_doors(&self) -> bool;
}

fn section_of([x, y, z]: [i32; 3]) -> [i32; 3] {
    [x >> SECTION_SHIFT, y >> SECTION_SHIFT, z >> SECTION_SHIFT]
}

fn section_center(section: [i32; 3]) -> [i32; 3] {
    section.map(|axis| (axis << SECTION_SHIFT) + SECTION_CENTER)
}

fn bottom_center([x, y, z]: [i32; 3]) -> [f64; 3] {
    [f64::from(x) + CENTER, f64::from(y), f64::from(z) + CENTER]
}

fn block_of(position: [f64; 3]) -> [i32; 3] {
    position.map(|axis| axis.floor() as i32)
}

pub fn is_village<C: VillageView>(mob: &mut C, block: [i32; 3]) -> bool {
    close_to_village(mob, block, VILLAGE_SECTIONS)
}

pub fn close_to_village<C: VillageView>(mob: &mut C, block: [i32; 3], sections: i32) -> bool {
    sections <= NEAR_VILLAGE_SECTIONS && mob.sections_to_village(section_of(block)) <= sections
}

fn section_cube(center: [i32; 3], radius: i32) -> impl Iterator<Item = [i32; 3]> {
    let [x, y, z] = center;
    (z - radius..=z + radius).flat_map(move |z| (y - radius..=y + radius).flat_map(move |y| (x - radius..=x + radius).map(move |x| [x, y, z])))
}

pub fn section_closest_to_village<C: VillageView>(mob: &mut C, center: [i32; 3], radius: i32) -> Option<[i32; 3]> {
    let here = mob.sections_to_village(center);
    let mut best: Option<([i32; 3], i32)> = None;
    for section in section_cube(center, radius) {
        let distance = mob.sections_to_village(section);
        if distance < here && best.is_none_or(|(_, nearest)| distance < nearest) {
            best = Some((section, distance));
        }
    }
    best.map(|(section, _)| section)
}

pub struct MoveBackToVillageGoal {
    stroll: RandomStrollGoal,
}

impl MoveBackToVillageGoal {
    pub fn new(speed_modifier: f64, check_no_action_time: bool) -> MoveBackToVillageGoal {
        MoveBackToVillageGoal {
            stroll: RandomStrollGoal::with(speed_modifier, BACK_INTERVAL, check_no_action_time),
        }
    }
}

fn towards_village<C: VillageView>(mob: &mut C) -> Option<[f64; 3]> {
    let section = section_of(mob.body().block_position());
    let optimal = section_closest_to_village(mob, section, SECTION_SCAN_RADIUS)?;
    pos_towards(mob, STROLL_HORIZONTAL, STROLL_VERTICAL, bottom_center(section_center(optimal)), SPREAD)
}

impl<C: VillageView> Goal<C> for MoveBackToVillageGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        let block = mob.body().block_position();
        !is_village(mob, block) && self.stroll.try_start(mob, towards_village)
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        Goal::<C>::can_continue_to_use(&mut self.stroll, mob)
    }

    fn start(&mut self, mob: &mut C) {
        Goal::<C>::start(&mut self.stroll, mob);
    }

    fn stop(&mut self, mob: &mut C) {
        Goal::<C>::stop(&mut self.stroll, mob);
    }
}

pub struct GolemRandomStrollInVillageGoal {
    stroll: RandomStrollGoal,
}

impl GolemRandomStrollInVillageGoal {
    pub fn new(speed_modifier: f64) -> GolemRandomStrollInVillageGoal {
        GolemRandomStrollInVillageGoal {
            stroll: RandomStrollGoal::with(speed_modifier, GOLEM_INTERVAL, false),
        }
    }
}

fn towards_anywhere<C: VillageView>(mob: &mut C) -> Option<[f64; 3]> {
    land_random_pos(mob, STROLL_HORIZONTAL, STROLL_VERTICAL)
}

fn towards_villager<C: VillageView>(mob: &mut C) -> Option<[f64; 3]> {
    let villagers = mob.villagers_wanting_golem(VILLAGER_SCAN);
    if villagers.is_empty() {
        return None;
    }
    let index = mob.level_random().next_int_bounded(villagers.len() as i32) as usize;
    land_pos_towards(mob, STROLL_HORIZONTAL, STROLL_VERTICAL, villagers[index])
}

fn towards_poi<C: VillageView>(mob: &mut C) -> Option<[f64; 3]> {
    let here = section_of(mob.body().block_position());
    let sections: Vec<[i32; 3]> = section_cube(here, SECTION_SCAN_RADIUS).filter(|&section| mob.sections_to_village(section) == 0).collect();
    if sections.is_empty() {
        return None;
    }
    let section = sections[mob.level_random().next_int_bounded(sections.len() as i32) as usize];
    let pois = mob.occupied_pois(section_center(section), SECTION_POI_RADIUS);
    if pois.is_empty() {
        return None;
    }
    let poi = pois[mob.level_random().next_int_bounded(pois.len() as i32) as usize];
    land_pos_towards(mob, STROLL_HORIZONTAL, STROLL_VERTICAL, bottom_center(poi))
}

fn golem_position<C: VillageView>(mob: &mut C) -> Option<[f64; 3]> {
    if mob.level_random().next_float() < TOWARDS_ANYWHERE {
        return towards_anywhere(mob);
    }
    let target = if mob.level_random().next_float() < TOWARDS_VILLAGER {
        towards_villager(mob).or_else(|| towards_poi(mob))
    } else {
        towards_poi(mob).or_else(|| towards_villager(mob))
    };
    target.or_else(|| towards_anywhere(mob))
}

impl<C: VillageView> Goal<C> for GolemRandomStrollInVillageGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        self.stroll.try_start(mob, golem_position)
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        Goal::<C>::can_continue_to_use(&mut self.stroll, mob)
    }

    fn start(&mut self, mob: &mut C) {
        Goal::<C>::start(&mut self.stroll, mob);
    }

    fn stop(&mut self, mob: &mut C) {
        Goal::<C>::stop(&mut self.stroll, mob);
    }
}

pub struct StrollThroughVillageGoal {
    interval: i32,
    wanted: Option<[i32; 3]>,
}

impl StrollThroughVillageGoal {
    pub fn new(interval: i32) -> StrollThroughVillageGoal {
        StrollThroughVillageGoal {
            interval: reduced_tick_delay(interval),
            wanted: None,
        }
    }

    fn move_randomly<C: VillageView>(mob: &mut C) {
        let [x, y, z] = mob.body().block_position();
        let random = mob.random();
        let dx = -RANDOM_REACH + random.next_int_bounded(RANDOM_SPAN);
        let dz = -RANDOM_REACH + random.next_int_bounded(RANDOM_SPAN);
        let target = surface_block(mob, [x + dx, y, z + dz]);
        mob.move_to(target.map(f64::from), STROLL_SPEED);
    }
}

fn surface_block<C: VillageView>(mob: &C, [x, _, z]: [i32; 3]) -> [i32; 3] {
    [x, mob.surface(x, z), z]
}

fn closer_to_center_than([x, y, z]: [i32; 3], position: [f64; 3], distance: f64) -> bool {
    let (dx, dy, dz) = (f64::from(x) + CENTER - position[0], f64::from(y) + CENTER - position[1], f64::from(z) + CENTER - position[2]);
    dx * dx + dy * dy + dz * dz < distance * distance
}

fn normalize([x, y, z]: [f64; 3]) -> [f64; 3] {
    let length = (x * x + y * y + z * z).sqrt();
    if length < NORMALIZE_MIN { [0.0; 3] } else { [x / length, y / length, z / length] }
}

impl<C: VillageView> Goal<C> for StrollThroughVillageGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        if mob.has_controlling_passenger() || mob.bright_outside() || mob.random().next_int_bounded(self.interval) != 0 {
            return false;
        }
        let block = mob.body().block_position();
        if !close_to_village(mob, block, NEAR_VILLAGE_SECTIONS) {
            return false;
        }
        let position = land_random_pos_weighted(mob, WANDER_HORIZONTAL, STROLL_VERTICAL, |mob, block| -f64::from(mob.sections_to_village(section_of(block))));
        self.wanted = position.map(block_of);
        self.wanted.is_some()
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        self.wanted.is_some() && !mob.navigation_done() && mob.navigation_target() == self.wanted
    }

    fn tick(&mut self, mob: &mut C) {
        let Some(wanted) = self.wanted else {
            return;
        };
        let position = mob.body().position();
        if !mob.navigation_done() || closer_to_center_than(wanted, position, STROLL_DISTANCE) {
            return;
        }
        let target = bottom_center(wanted);
        let away = [0, 1, 2].map(|axis| position[axis] - target[axis]);
        let pulled = [0, 1, 2].map(|axis| away[axis] * STROLL_PULL + target[axis]);
        let direction = normalize([0, 1, 2].map(|axis| pulled[axis] - position[axis]));
        let moved = [0, 1, 2].map(|axis| direction[axis] * STROLL_DISTANCE + position[axis]);
        let path_target = surface_block(mob, block_of(moved));
        if !mob.move_to(path_target.map(f64::from), STROLL_SPEED) {
            StrollThroughVillageGoal::move_randomly(mob);
        }
    }
}

pub struct MoveThroughVillageGoal {
    speed_modifier: f64,
    only_at_night: bool,
    distance_to_poi: i32,
    poi: [i32; 3],
    visited: Vec<[i32; 3]>,
}

impl MoveThroughVillageGoal {
    pub fn new(speed_modifier: f64, only_at_night: bool, distance_to_poi: i32) -> MoveThroughVillageGoal {
        MoveThroughVillageGoal {
            speed_modifier,
            only_at_night,
            distance_to_poi,
            poi: [0; 3],
            visited: Vec::new(),
        }
    }

    fn unvisited<C: VillageView>(&self, mob: &mut C, center: [i32; 3]) -> Option<[i32; 3]> {
        mob.village_pois(center, POI_RADIUS).into_iter().find(|poi| !self.visited.contains(poi))
    }

    fn poi_weight<C: VillageView>(&self, mob: &mut C, block: [i32; 3], from: [i32; 3]) -> f64 {
        if !is_village(mob, block) {
            return f64::NEG_INFINITY;
        }
        let Some(poi) = self.unvisited(mob, block) else {
            return f64::NEG_INFINITY;
        };
        let [dx, dy, dz] = [0, 1, 2].map(|axis| f64::from(poi[axis]) - f64::from(from[axis]));
        -(dx * dx + dy * dy + dz * dz)
    }

    fn path_with_doors<C: VillageWalkerView>(mob: &mut C, block: [i32; 3]) -> Option<Vec<[i32; 3]>> {
        let doors = mob.can_deal_with_doors();
        mob.set_can_open_doors(doors);
        let path = mob.create_path_to_block(block, 0);
        mob.set_can_open_doors(true);
        path
    }

    fn find_path<C: VillageWalkerView>(&self, mob: &mut C) -> Option<Vec<[i32; 3]>> {
        if let Some(path) = MoveThroughVillageGoal::path_with_doors(mob, self.poi) {
            return Some(path);
        }
        let step = pos_towards(mob, STROLL_HORIZONTAL, STROLL_VERTICAL, bottom_center(self.poi), SPREAD)?;
        MoveThroughVillageGoal::path_with_doors(mob, block_of(step))
    }
}

impl<C: VillageWalkerView> Goal<C> for MoveThroughVillageGoal {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move])
    }

    fn can_use(&mut self, mob: &mut C) -> bool {
        if !mob.ground_navigation() {
            return false;
        }
        if self.visited.len() > VISITED_LIMIT {
            self.visited.remove(0);
        }
        if self.only_at_night && mob.bright_outside() {
            return false;
        }
        let from = mob.body().block_position();
        if !close_to_village(mob, from, NEAR_VILLAGE_SECTIONS) {
            return false;
        }
        let Some(position) = land_random_pos_weighted(mob, WANDER_HORIZONTAL, STROLL_VERTICAL, |mob, block| self.poi_weight(mob, block, from)) else {
            return false;
        };
        let Some(poi) = self.unvisited(mob, block_of(position)) else {
            return false;
        };
        self.poi = poi;
        let Some(path) = self.find_path(mob) else {
            return false;
        };
        for [x, y, z] in path {
            if mob.is_wooden_door_at([x, y + 1, z]) {
                return mob.create_path_to_block([x, y, z], 0).is_some();
            }
        }
        true
    }

    fn opening(&self) -> Opening {
        if self.visited.len() > VISITED_LIMIT { Opening::Ask } else { Opening::Look }
    }

    fn misses(&self, around: &dyn Bystander) -> bool {
        self.only_at_night && around.bright_outside() || around.sections_to_village() > NEAR_VILLAGE_SECTIONS
    }

    fn can_continue_to_use(&mut self, mob: &mut C) -> bool {
        let reach = f64::from(mob.width() + self.distance_to_poi as f32);
        !mob.navigation_done() && !closer_to_center_than(self.poi, mob.body().position(), reach)
    }

    fn start(&mut self, mob: &mut C) {
        mob.follow_block_path(self.speed_modifier);
    }

    fn stop(&mut self, mob: &mut C) {
        if mob.navigation_done() || closer_to_center_than(self.poi, mob.body().position(), f64::from(self.distance_to_poi)) {
            self.visited.push(self.poi);
        }
    }
}
