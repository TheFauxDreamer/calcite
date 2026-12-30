use calcite_random::LegacyRandom;
use calcite_world::{Chunk, cell_of};

use super::surface::{Surface, Verdict};
use super::{ChunkTickRules, PRECIPITATION_CHANCE, advance};
use crate::world::chunk_map::{ChunkMap, ChunkPos};
use crate::world::chunk_stamps::ChunkStamps;
use crate::world::{Level, Slot};

const PLANNED: usize = 12;
const GLANCED: usize = 7;
const COUNT_BITS: u32 = 4;
const COUNT_MASK: u16 = (1 << COUNT_BITS) - 1;
const LOOK_CLOSER: u16 = COUNT_MASK;
const USUAL_SPEED: i32 = 3;
const LOOKAHEAD: usize = 8;
const LOOKBEHIND: usize = 4;
const UNPLACED: u32 = u32::MAX;
const WORN: u8 = 24;
const GROWTH: usize = 64;

const READ: u8 = 1;
const COLUMNS_SEEN: u8 = 1 << 1;
const COLUMNS_READ: u8 = 1 << 2;
const STILL: u8 = 1 << 3;
const SURFACE_READ: u8 = 1 << 4;

#[derive(Clone, Copy)]
pub(super) struct Glance {
    mark: u16,
    layers: [u16; GLANCED],
}

#[derive(Clone, Copy)]
#[repr(C)]
pub(super) struct Plan {
    pub pos: ChunkPos,
    count: u8,
    known: u8,
    looks: u8,
    sections: [u8; PLANNED],
    pub surface: Surface,
    cells: [u64; PLANNED],
}

#[derive(Clone, Copy)]
pub(super) struct Stop {
    pub section: usize,
    pub remaining: i32,
    pub within: [i32; 3],
}

struct Halt {
    at: usize,
    stop: Option<Stop>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Lesson {
    Known(bool),
    Due,
    Early,
}

pub(super) fn index_of([x, y, z]: [i32; 3]) -> usize {
    ((y as usize) << 8) | ((z as usize) << 4) | (x as usize)
}

impl Glance {
    fn unread(pos: ChunkPos) -> Glance {
        Glance { mark: ChunkStamps::slot(pos) << COUNT_BITS | LOOK_CLOSER, layers: [0; GLANCED] }
    }

    fn set_count(&mut self, count: usize) {
        let count = u16::try_from(count).ok().filter(|&count| usize::from(count) <= GLANCED).unwrap_or(LOOK_CLOSER);
        self.mark = self.mark & !COUNT_MASK | count;
    }

    #[inline(always)]
    fn slot(&self) -> u16 {
        self.mark >> COUNT_BITS
    }

    #[inline(always)]
    fn count(&self) -> u16 {
        self.mark & COUNT_MASK
    }

    pub fn layers(&self, section: usize) -> u16 {
        self.layers.get(section).copied().unwrap_or(u16::MAX)
    }
}

impl Plan {
    pub fn unread(pos: ChunkPos) -> Plan {
        Plan { pos, count: 0, known: 0, looks: 0, sections: [0; PLANNED], surface: Surface::unread(), cells: [0; PLANNED] }
    }

    pub fn forget(&mut self, glance: &mut Glance) {
        self.known = 0;
        *glance = Glance::unread(self.pos);
    }

    pub fn is_read(&self) -> bool {
        self.known & READ != 0
    }

    pub fn len(&self) -> usize {
        usize::from(self.count)
    }

    pub fn section(&self, at: usize) -> usize {
        usize::from(self.sections[at])
    }

    pub fn may_tick(&self, at: usize, index: usize) -> bool {
        self.cells[at] >> cell_of(index) & 1 != 0
    }

    fn read(&mut self, glance: &mut Glance, chunk: &Chunk, sections: usize) {
        *self = Plan::unread(self.pos);
        *glance = Glance::unread(self.pos);
        let mut count = 0;
        for (index, section) in chunk.sections.iter().take(sections).enumerate().filter(|(_, section)| section.is_randomly_ticking()) {
            let (Some(kept), Ok(index)) = (self.sections.get_mut(count), u8::try_from(index)) else {
                return;
            };
            *kept = index;
            self.cells[count] = section.ticking_cells();
            if let Some(layers) = glance.layers.get_mut(count) {
                *layers = section.ticking_layers();
            }
            count += 1;
        }
        glance.set_count(count);
        self.count = count as u8;
        self.known = READ;
    }

    pub fn still_columns(&mut self) -> Lesson {
        self.lesson(COLUMNS_SEEN, COLUMNS_READ, |plan| plan.known & STILL != 0)
    }

    pub fn learn_columns(&mut self, still: bool) {
        self.known |= COLUMNS_READ | if still { STILL } else { 0 };
    }

    pub fn note_look(&mut self) {
        self.looks = self.looks.saturating_add(1);
    }

    pub fn is_worn(&self) -> bool {
        self.looks >= WORN && self.known & SURFACE_READ == 0
    }

    pub fn learn_surface(&mut self, surface: Surface) {
        self.known |= SURFACE_READ;
        self.surface = surface;
    }

    fn lesson(&mut self, seen: u8, read: u8, holds: impl FnOnce(&Plan) -> bool) -> Lesson {
        if self.known & read != 0 {
            return Lesson::Known(holds(self));
        }
        let due = self.known & seen != 0;
        self.known |= seen;
        if due { Lesson::Due } else { Lesson::Early }
    }
}

#[derive(Clone, Copy)]
struct Place {
    pos: ChunkPos,
    plan: u32,
}

#[derive(Default)]
struct Round {
    glances: Vec<Glance>,
    places: Vec<Place>,
}

#[derive(Default)]
pub struct TickPlans {
    version: Option<(u64, u64)>,
    seen: u64,
    round: Round,
    spare: Round,
    plans: Vec<Plan>,
    free: Vec<u32>,
}

impl TickPlans {
    pub(super) fn add(&mut self, pos: ChunkPos) {
        let plan = match self.free.pop() {
            Some(plan) => {
                self.plans[plan as usize] = Plan::unread(pos);
                plan
            }
            None => {
                if self.plans.len() == self.plans.capacity() {
                    self.plans.reserve_exact(GROWTH);
                }
                self.plans.push(Plan::unread(pos));
                (self.plans.len() - 1) as u32
            }
        };
        self.round.glances.push(Glance::unread(pos));
        self.round.places.push(Place { pos, plan });
    }

    fn follow(&mut self, chunk_map: &ChunkMap) {
        let version = chunk_map.ticking_version();
        if self.version == Some(version) {
            return;
        }
        self.version = Some(version);
        let mut last = std::mem::replace(&mut self.round, std::mem::take(&mut self.spare));
        let mut next = 0;
        for pos in chunk_map.random_ticking_chunks() {
            let ahead = last.places[next..].iter().take(LOOKAHEAD).position(|place| place.pos == pos).map(|ahead| next + ahead);
            let found = ahead.or_else(|| (next.saturating_sub(LOOKBEHIND)..next).find(|&at| last.places[at].pos == pos));
            let Some(found) = found else {
                self.add(pos);
                continue;
            };
            self.round.glances.push(last.glances[found]);
            self.round.places.push(last.places[found]);
            last.places[found].plan = UNPLACED;
            next = next.max(found + 1);
        }
        self.free.extend(last.places.iter().map(|place| place.plan).filter(|&plan| plan != UNPLACED));
        last.glances.clear();
        last.places.clear();
        self.spare = last;
    }

    pub(super) fn len(&self) -> usize {
        self.round.places.len()
    }

    pub(super) fn at(&mut self, at: usize) -> Option<(&mut Plan, &mut Glance)> {
        let place = self.round.places.get(at)?;
        Some((&mut self.plans[place.plan as usize], &mut self.round.glances[at]))
    }
}

impl Level {
    /// `tickChunk` for each block-ticking chunk; a mod's work after each (F&F's zombie horse trap), if given.
    pub fn tick_random_chunks(&mut self, rules: &ChunkTickRules, after_chunk: Option<&mut dyn FnMut(&mut Level, (i32, i32))>) {
        let mut ticked = std::mem::take(&mut self.tick_plans);
        ticked.follow(&self.chunk_map);
        match after_chunk {
            Some(after) => self.tick_planned_chunks_one_by_one(&mut ticked, rules, after),
            None => self.tick_planned_chunks(&mut ticked, rules),
        }
        self.tick_plans = ticked;
    }

    pub(super) fn tick_planned_chunks(&mut self, ticked: &mut TickPlans, rules: &ChunkTickRules) {
        let started = self.chunks.writes();
        let mut from = 0;
        while from < ticked.len() {
            let mut random = self.random.current();
            let mut value = self.rand_value;
            let Halt { at, stop } = match rules.speed {
                USUAL_SPEED => self.pass_quiet((&*ticked, from), USUAL_SPEED, &mut random, &mut value),
                speed => self.pass_quiet((&*ticked, from), speed, &mut random, &mut value),
            };
            *self.random = random;
            self.rand_value = value;
            let seen = ticked.seen;
            if let Some(planned) = ticked.at(at) {
                self.tick_planned_chunk(planned, seen, stop, rules);
            }
            from = at + 1;
        }
        ticked.seen = started;
    }

    /// The same, but with a turn for a mod after each chunk, so no chunk can be passed before the one ahead is done.
    fn tick_planned_chunks_one_by_one(&mut self, ticked: &mut TickPlans, rules: &ChunkTickRules, after: &mut dyn FnMut(&mut Level, ChunkPos)) {
        let started = self.chunks.writes();
        let seen = ticked.seen;
        for at in 0..ticked.len() {
            let Some(planned) = ticked.at(at) else {
                break;
            };
            let pos = planned.0.pos;
            self.tick_planned_chunk(planned, seen, None, rules);
            after(self, pos);
        }
        ticked.seen = started;
    }

    #[inline(always)]
    fn pass_quiet(&self, (ticked, from): (&TickPlans, usize), speed: i32, random: &mut LegacyRandom, rand_value: &mut i32) -> Halt {
        let stamps = self.chunks.stamps();
        let TickPlans { round: Round { glances, places }, plans, seen, .. } = ticked;
        let mut drawn = random.clone();
        let mut value = *rand_value;
        let mut halt = Halt { at: glances.len(), stop: None };
        'chunks: for (at, (glance, place)) in (from..).zip(glances[from..].iter().zip(&places[from..])) {
            let count = glance.count();
            if count == LOOK_CLOSER || !stamps.slot_quiet_since(glance.slot(), *seen) || !drawn.misses::<PRECIPITATION_CHANCE>(speed) {
                halt.at = at;
                break;
            }
            for (section, &layers) in glance.layers.iter().take(usize::from(count)).enumerate() {
                for left in (0..speed).rev() {
                    let within = advance(&mut value);
                    if layers >> within[1] & 1 == 0 || self.passes_planned(&plans[place.plan as usize], section, within, &mut drawn) {
                        continue;
                    }
                    halt = Halt { at, stop: Some(Stop { section, remaining: left, within }) };
                    break 'chunks;
                }
            }
        }
        *random = drawn;
        *rand_value = value;
        halt
    }

    #[inline(always)]
    fn passes_planned(&self, plan: &Plan, section: usize, within: [i32; 3], random: &mut LegacyRandom) -> bool {
        let [x, y, z] = within;
        let pos = [(plan.pos.0 << 4) + x, self.section_floor(plan.section(section)) + y, (plan.pos.1 << 4) + z];
        match plan.surface.verdict(pos) {
            Verdict::Nothing => true,
            Verdict::Quiet { open } => self.passes_quiet_turf(pos, open && self.light.quiet_since(plan.pos, plan.surface.lights()), random),
            Verdict::Unknown => !plan.may_tick(section, index_of(within)),
        }
    }

    pub(super) fn section_floor(&self, index: usize) -> i32 {
        self.min_y() + ((index as i32) << 4)
    }

    pub(super) fn plan_holds(&self, plan: &Plan, since: u64) -> bool {
        plan.is_read() && self.chunks.quiet_since(plan.pos, since)
    }

    pub(super) fn read_plan(&self, plan: &mut Plan, glance: &mut Glance) {
        match self.chunks.get(&plan.pos) {
            Some(Slot { chunk, .. }) => plan.read(glance, chunk, self.dimension_type.section_count()),
            None => plan.forget(glance),
        }
    }
}
