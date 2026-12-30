use std::cell::Cell;

use super::Entities;
use super::cells::Footprint;
use super::entity::{Behavior, Entity};
use super::mob::requires_custom_persistence;
use super::pushing::Bulk;
use crate::physics::Aabb;

pub const NO_SLOT: u32 = u32::MAX;
const NO_GROUP: u32 = u32::MAX;
const UNSURE: Aabb = Aabb { min: [f64::NAN; 3], max: [f64::NAN; 3] };
const EMPTY: Aabb = Aabb { min: [f64::INFINITY; 3], max: [f64::NEG_INFINITY; 3] };

#[derive(Clone, Copy)]
pub struct Spot {
    pub position: [f64; 3],
    pub carrying: bool,
}

impl Spot {
    fn of(entity: &Entity) -> Spot {
        Spot { position: entity.body.position, carrying: !entity.passengers.is_empty() }
    }
}

#[derive(Clone, Copy)]
pub struct Facts {
    pub gone: bool,
    pub mob: bool,
    pub stays: bool,
    pub steady: bool,
}

impl Facts {
    fn of(entity: &Entity) -> Facts {
        let (mob, stays, settled) = match &entity.behavior {
            Behavior::Mob(mob) => (true, mob.persistence_required || requires_custom_persistence(entity), !mob.living.effects_dirty),
            Behavior::Frame(_) => (false, false, false),
            _ => (false, false, true),
        };
        let unsent = entity.data.is_dirty() || entity.body.needs_sync || entity.body.sync_position || entity.sync_velocity;
        Facts { gone: entity.removed, mob, stays, steady: settled && !unsent && entity.passengers.is_empty() }
    }
}

#[derive(Clone, Copy)]
enum Reach {
    Unknown,
    Gone,
    Area(Aabb),
}

const NO_POSITION: u16 = u16::MAX;
const FULL_REBUILD: u64 = u64::MAX;

#[repr(align(64))]
struct Row {
    reach: Cell<Reach>,
    spot: Cell<Option<(i32, Spot)>>,
    facts: Cell<Option<(i32, Facts)>>,
    group: Cell<u32>,
    position: Cell<u16>,
    footprint: Cell<Footprint>,
    bulky: Cell<bool>,
}

impl Row {
    fn empty() -> Row {
        Row {
            reach: Cell::new(Reach::Unknown),
            spot: Cell::new(None),
            facts: Cell::new(None),
            group: Cell::new(NO_GROUP),
            position: Cell::new(NO_POSITION),
            footprint: Cell::new(Footprint::NONE),
            bulky: Cell::new(false),
        }
    }

    fn unlist(&self) {
        self.reach.set(Reach::Unknown);
        self.spot.set(None);
        self.facts.set(None);
        self.bulky.set(false);
    }
}

#[derive(Default)]
pub struct Reaches {
    rows: Vec<Row>,
    bulks: Vec<Cell<Option<(i32, Bulk)>>>,
    stirs: Cell<u64>,
    bounds: Vec<Cell<Aabb>>,
    dirty: Vec<Cell<u64>>,
    free: Vec<u32>,
}

impl Reaches {
    pub fn claim(&mut self) -> u32 {
        if let Some(slot) = self.free.pop() {
            return slot;
        }
        self.rows.push(Row::empty());
        self.bulks.push(Cell::new(None));
        (self.rows.len() - 1) as u32
    }

    #[inline]
    fn row(&self, slot: u32) -> Option<&Row> {
        self.rows.get(slot as usize)
    }

    pub fn release(&mut self, slot: u32) {
        if let Some(row) = self.rows.get_mut(slot as usize) {
            *row = Row::empty();
            self.stir();
            self.free.push(slot);
        }
    }

    fn stir(&self) {
        self.stirs.set(self.stirs.get() + 1);
    }

    pub fn lent<'a>(&self, entity: &'a mut Entity) -> &'a mut Entity {
        self.forget(entity.slot);
        entity
    }

    pub fn settle(&self, entity: &Entity) {
        let Some(row) = self.row(entity.slot) else {
            return;
        };
        let reach = if entity.removed { Reach::Gone } else { Reach::Area(entity.bounding_box()) };
        row.reach.set(reach);
        row.facts.set(Some((entity.id, Facts::of(entity))));
        row.spot.set((!entity.removed).then(|| (entity.id, Spot::of(entity))));
        row.bulky.set(false);
        self.stir();
        self.widen(row, reach);
        if let Reach::Area(area) = reach
            && !row.footprint.get().holds(&Footprint::of(&area, entity.section))
        {
            self.mark_stale(row);
        }
    }

    pub fn forget(&self, slot: u32) {
        let Some(row) = self.row(slot) else {
            return;
        };
        row.unlist();
        self.stir();
        self.mark_stale(row);
        if let Some(bounds) = self.bounds_of(row) {
            bounds.set(UNSURE);
        }
    }

    pub fn unlist(&self, slot: u32) {
        if let Some(row) = self.row(slot) {
            row.unlist();
            self.stir();
        }
    }

    pub fn renew_facts(&self, entity: &Entity) {
        if let Some(row) = self.row(entity.slot) {
            row.facts.set(Some((entity.id, Facts::of(entity))));
        }
    }

    pub fn forget_facts(&self, slot: u32) {
        if let Some(row) = self.row(slot) {
            row.facts.set(None);
        }
    }

    pub fn join(&mut self, slot: u32, (group, fresh): (u32, bool)) {
        let Some(row) = self.rows.get(slot as usize) else {
            return;
        };
        row.group.set(group);
        row.position.set(NO_POSITION);
        if self.bounds.len() <= group as usize {
            self.bounds.resize_with(group as usize + 1, || Cell::new(UNSURE));
        }
        if self.dirty.len() <= group as usize {
            self.dirty.resize_with(group as usize + 1, || Cell::new(FULL_REBUILD));
        }
        match row.reach.get() {
            reach @ (Reach::Area(_) | Reach::Gone) if !fresh => self.widen(row, reach),
            _ => self.bounds[group as usize].set(UNSURE),
        }
    }

    fn widen(&self, row: &Row, reach: Reach) {
        let (Some(cell), Reach::Area(area)) = (self.bounds_of(row), reach) else {
            return;
        };
        let bounds = cell.get();
        if !bounds.min[0].is_nan() {
            cell.set(union(&bounds, &area));
        }
    }

    pub(super) fn footprint(&self, slot: u32) -> Footprint {
        self.row(slot).map_or(Footprint::NONE, |row| row.footprint.get())
    }

    pub(super) fn set_footprint(&self, slot: u32, footprint: Footprint) {
        if let Some(row) = self.row(slot) {
            row.footprint.set(footprint);
        }
    }

    pub(super) fn set_position(&self, slot: u32, position: usize) {
        if let Some(row) = self.row(slot) {
            row.position.set(if position < 64 { position as u16 } else { NO_POSITION });
        }
    }

    pub(super) fn take_dirty(&self, group: u32) -> u64 {
        self.dirty.get(group as usize).map_or(FULL_REBUILD, |flag| flag.replace(0))
    }

    fn mark_stale(&self, row: &Row) {
        if let Some(flag) = self.dirty.get(row.group.get() as usize) {
            let pos = row.position.get();
            if pos < 64 {
                flag.set(flag.get() | (1u64 << pos));
            } else {
                flag.set(FULL_REBUILD);
            }
        }
    }

    fn bounds_of(&self, row: &Row) -> Option<&Cell<Aabb>> {
        self.bounds.get(row.group.get() as usize)
    }
}

impl Entities {
    pub(in crate::game) fn stirs(&self) -> u64 {
        self.reaches.stirs.get()
    }

    pub(in crate::game) fn push(&mut self, id: i32, impulse: [f64; 3]) {
        if let Some(entity) = self.members.get_mut(&id) {
            self.reaches.forget_facts(entity.slot);
            entity.push(impulse);
        }
    }

    pub(super) fn member_bulk(&self, id: i32) -> Option<(&Entity, Bulk)> {
        let entity = self.members.get(&id)?;
        let Some(row) = self.reaches.row(entity.slot) else {
            return Some((entity, Bulk::of(entity)));
        };
        let cell = &self.reaches.bulks[entity.slot as usize];
        if row.bulky.get()
            && let Some((owner, bulk)) = cell.get()
            && owner == id
        {
            return Some((entity, bulk));
        }
        let bulk = Bulk::of(entity);
        cell.set(Some((id, bulk)));
        row.bulky.set(true);
        Some((entity, bulk))
    }

    pub(in crate::game) fn facts_in_slot(&self, id: i32, slot: u32) -> Option<Facts> {
        let cell = self.reaches.row(slot).map(|row| &row.facts);
        if let Some((owner, facts)) = cell.and_then(Cell::get)
            && owner == id
        {
            return Some(facts);
        }
        let entity = self.members.get(&id)?;
        let facts = Facts::of(entity);
        if let Some(cell) = cell.filter(|_| entity.slot == slot) {
            cell.set(Some((id, facts)));
        }
        Some(facts)
    }

    pub(in crate::game) fn spot_in_slot(&self, id: i32, slot: u32) -> Option<Spot> {
        let cell = self.reaches.row(slot).map(|row| &row.spot);
        if let Some((owner, spot)) = cell.and_then(Cell::get)
            && owner == id
        {
            return Some(spot);
        }
        let entity = self.members.get(&id)?;
        let spot = Spot::of(entity);
        if let Some(cell) = cell.filter(|_| entity.slot == slot) {
            cell.set(Some((id, spot)));
        }
        Some(spot)
    }

    pub(super) fn section_reaches(&self, group: u32, ids: &[i32], slots: &[u32], area: &Aabb) -> bool {
        let Some(cell) = self.reaches.bounds.get(group as usize) else {
            return true;
        };
        let mut bounds = cell.get();
        if bounds.min[0].is_nan() {
            bounds = EMPTY;
            for (&id, &slot) in ids.iter().zip(slots) {
                if let Some(reach) = self.reach_of(id, slot) {
                    bounds = union(&bounds, &reach);
                }
            }
            cell.set(bounds);
        }
        bounds.intersects(area)
    }

    pub(super) fn reach_of(&self, id: i32, slot: u32) -> Option<Aabb> {
        let cell = &self.reaches.row(slot)?.reach;
        let reach = match cell.get() {
            Reach::Unknown => {
                let entity = self.members.get(&id)?;
                let reach = if entity.removed { Reach::Gone } else { Reach::Area(entity.bounding_box()) };
                cell.set(reach);
                reach
            }
            known => known,
        };
        match reach {
            Reach::Area(bounds) => Some(bounds),
            _ => None,
        }
    }

    pub(super) fn reaches(&self, id: i32, slot: u32, area: &Aabb) -> bool {
        self.reach_of(id, slot).is_some_and(|bounds| bounds.intersects(area))
    }
}

fn union(first: &Aabb, second: &Aabb) -> Aabb {
    Aabb { min: [0, 1, 2].map(|axis| first.min[axis].min(second.min[axis])), max: [0, 1, 2].map(|axis| first.max[axis].max(second.max[axis])) }
}
