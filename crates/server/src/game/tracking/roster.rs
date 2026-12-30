use calcite_java::OpenHashMap;

use super::entity::Synced;
use super::viewers::Viewers;
use super::{Bar, Owner, section_of};
use crate::game::entities::{Entities, NO_SLOT};
use crate::game::shared::Shared;
use crate::messages::ConnectionId;

pub const BLOCK: usize = 64;
const NOWHERE: f64 = f64::INFINITY;
const UNRANKED: u32 = u32::MAX;

pub struct Tracked {
    pub kind: i32,
    pub interval: i32,
    pub track_delta: bool,
    pub seen_by: Vec<ConnectionId>,
    pub synced: Box<Synced>,
    pub boss_bar: Option<Box<Bar>>,
}

#[derive(Clone, Copy)]
pub struct Row {
    pub id: i32,
    pub slot: u32,
    pub range: i32,
    pub section: [i32; 3],
    pub owner: Owner,
    pub section_changed: bool,
    ticking: bool,
    ticking_at: Option<u64>,
    steady_left: u32,
    steady_owed: u32,
}

pub struct Block {
    pub x: [f64; BLOCK],
    pub z: [f64; BLOCK],
    pub reach: [f64; BLOCK],
    pub carrying: u64,
    pub strayed: u64,
    pub players: u64,
    crossed: u64,
}

#[derive(Default)]
struct Reaches {
    view_blocks: i32,
    ranges: Vec<(i32, i32)>,
}

#[derive(Default)]
pub struct Roster {
    seats: OpenHashMap<i32, u32>,
    rows: Vec<Row>,
    tracked: Vec<Option<Tracked>>,
    blocks: Vec<Block>,
    free: Vec<u32>,
    players: Vec<u32>,
    order: Vec<u32>,
    ranks: Vec<u32>,
    ordered: bool,
    placed: Option<u64>,
    reaches: Reaches,
    pub viewers: Viewers,
}

impl Row {
    pub fn new(id: i32, owner: Owner, slot: u32, range: i32, position: [f64; 3]) -> Row {
        Row { id, slot, range, section: section_of(position), owner, section_changed: false, ticking: false, ticking_at: None, steady_left: 0, steady_owed: 0 }
    }

    pub fn chunk(&self) -> (i32, i32) {
        (self.section[0], self.section[2])
    }

    pub fn ticks(&mut self, version: u64, ticks: impl FnOnce((i32, i32)) -> bool) -> bool {
        if self.ticking_at != Some(version) {
            self.ticking = ticks(self.chunk());
            self.ticking_at = Some(version);
        }
        self.ticking
    }

    pub fn pass_steadily(&mut self) -> bool {
        if self.steady_left == 0 {
            return false;
        }
        self.steady_left -= 1;
        self.steady_owed += 1;
        true
    }

    pub fn wake(&mut self, tracked: &mut Tracked) {
        self.steady_left = 0;
        tracked.synced.catch_up(std::mem::take(&mut self.steady_owed));
    }

    pub fn rest(&mut self, tracked: &Tracked) {
        self.steady_left = tracked.synced.steady_passes(tracked.interval);
    }
}

impl Block {
    fn empty() -> Block {
        Block { x: [NOWHERE; BLOCK], z: [NOWHERE; BLOCK], reach: [0.0; BLOCK], carrying: 0, strayed: 0, players: 0, crossed: 0 }
    }

    pub fn near(&self, [x, _, z]: [f64; 3]) -> u64 {
        let mut near = [false; BLOCK];
        for (at, near) in near.iter_mut().enumerate() {
            let (dx, dz) = (x - self.x[at], z - self.z[at]);
            *near = dx * dx + dz * dz <= self.reach[at];
        }
        packed(&near)
    }
}

fn packed(flags: &[bool; BLOCK]) -> u64 {
    const GATHER: u64 = 0x0102_0408_1020_4080;
    flags.as_chunks::<8>().0.iter().enumerate().fold(0, |bits, (at, flags)| {
        let byte = u64::from_le_bytes(flags.map(u8::from)).wrapping_mul(GATHER) >> 56;
        bits | byte << (at * 8)
    })
}

fn bits(mut word: u64) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        let at = (word != 0).then(|| word.trailing_zeros() as usize)?;
        word &= word - 1;
        Some(at)
    })
}

pub fn seats(blocks: impl Iterator<Item = u64>) -> impl Iterator<Item = u32> {
    blocks.enumerate().flat_map(|(block, word)| bits(word).map(move |at| (block * BLOCK + at) as u32))
}

impl Reaches {
    fn scaled(&self, range: i32) -> Option<i32> {
        self.ranges.iter().find(|(known, _)| *known == range).map(|&(_, scaled)| scaled)
    }

    fn squared(&self, range: i32) -> f64 {
        let reach = f64::from(self.scaled(range).unwrap_or(range).min(self.view_blocks));
        reach * reach
    }

    fn hold(&self, shared: &Shared, view_blocks: i32) -> bool {
        self.view_blocks == view_blocks && self.ranges.iter().all(|&(range, scaled)| shared.scaled_tracking_range(range) == scaled)
    }
}

impl Roster {
    pub fn seat(&self, id: i32) -> Option<u32> {
        self.seats.get(&id).copied()
    }

    pub fn get(&self, id: i32) -> Option<&Tracked> {
        self.tracked[self.seat(id)? as usize].as_ref()
    }

    pub fn boss_bars(&self) -> impl Iterator<Item = &Bar> {
        self.tracked.iter().flatten().filter_map(|tracked| tracked.boss_bar.as_deref())
    }

    pub fn row(&self, seat: u32) -> &Row {
        &self.rows[seat as usize]
    }

    pub fn row_mut(&mut self, seat: u32) -> &mut Row {
        &mut self.rows[seat as usize]
    }

    pub fn at(&mut self, seat: u32) -> Option<(&mut Row, &mut Tracked, &mut Viewers)> {
        let at = seat as usize;
        Some((&mut self.rows[at], self.tracked[at].as_mut()?, &mut self.viewers))
    }

    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    pub fn players(&self) -> &[u32] {
        &self.players
    }

    pub fn track(&mut self, row: Row, tracked: Tracked) -> u32 {
        let seat = match self.seat(row.id) {
            Some(seat) => {
                self.vacate(seat);
                seat
            }
            None => {
                let seat = self.free.pop().unwrap_or_else(|| self.grow());
                self.seats.insert(row.id, seat);
                self.ordered = false;
                seat
            }
        };
        let at = seat as usize;
        self.viewers.see_alone(seat, &tracked.seen_by);
        if row.owner != Owner::Entity {
            self.players.push(seat);
            self.blocks[at / BLOCK].players |= 1 << (at % BLOCK);
        }
        if self.reaches.scaled(row.range).is_none() {
            self.reaches.view_blocks = 0;
            self.reaches.ranges.push((row.range, row.range));
        }
        self.blocks[at / BLOCK].reach[at % BLOCK] = self.reaches.squared(row.range);
        self.rows[at] = row;
        self.tracked[at] = Some(tracked);
        self.placed = None;
        seat
    }

    fn grow(&mut self) -> u32 {
        if self.rows.len().is_multiple_of(BLOCK) {
            self.blocks.push(Block::empty());
            self.viewers.reach(self.blocks.len());
        }
        self.rows.push(Row::new(0, Owner::Entity, NO_SLOT, 0, [0.0; 3]));
        self.tracked.push(None);
        (self.rows.len() - 1) as u32
    }

    fn vacate(&mut self, seat: u32) -> Option<Tracked> {
        let at = seat as usize;
        self.viewers.forget_seat(seat);
        self.players.retain(|&player| player != seat);
        self.blocks[at / BLOCK].players &= !(1 << (at % BLOCK));
        self.rows[at] = Row::new(0, Owner::Entity, NO_SLOT, 0, [0.0; 3]);
        self.placed = None;
        self.tracked[at].take()
    }

    pub fn untrack(&mut self, id: i32) -> Option<Tracked> {
        let seat = self.seats.remove(&id)?;
        self.ordered = false;
        let left = self.vacate(seat);
        self.free.push(seat);
        left
    }

    fn sort(&mut self) {
        if self.ordered {
            return;
        }
        self.order.clear();
        self.order.extend(self.seats.values().copied());
        self.ranks.clear();
        self.ranks.resize(self.rows.len(), UNRANKED);
        for (rank, &seat) in (0..).zip(&self.order) {
            self.ranks[seat as usize] = rank;
        }
        self.ordered = true;
    }

    pub fn lend_order(&mut self) -> Vec<u32> {
        self.sort();
        std::mem::take(&mut self.order)
    }

    pub fn give_back(&mut self, order: Vec<u32>) {
        if self.ordered && self.order.is_empty() {
            self.order = order;
        }
    }

    pub fn rank(&mut self, seats: &mut [u32]) {
        if seats.len() > 1 {
            self.sort();
            seats.sort_unstable_by_key(|&seat| self.ranks[seat as usize]);
        }
    }

    pub fn place(&mut self, entities: &Entities) {
        if self.placed == Some(entities.stirs()) {
            return;
        }
        for (block, rows) in self.blocks.iter_mut().zip(self.rows.chunks(BLOCK)) {
            (block.carrying, block.strayed, block.crossed) = (0, 0, 0);
            for (at, row) in rows.iter().enumerate() {
                let spot = if row.slot == NO_SLOT { None } else { entities.spot_in_slot(row.id, row.slot) };
                let Some(spot) = spot else {
                    (block.x[at], block.z[at]) = (NOWHERE, NOWHERE);
                    continue;
                };
                (block.x[at], block.z[at]) = (spot.position[0], spot.position[2]);
                block.carrying |= u64::from(spot.carrying) << at;
                let [x, y, z] = section_of(spot.position);
                let strayed = [x, z] != [row.section[0], row.section[2]];
                block.strayed |= u64::from(strayed) << at;
                block.crossed |= u64::from(strayed || y != row.section[1]) << at;
            }
        }
        self.placed = Some(entities.stirs());
    }

    pub fn crossed(&self) -> impl Iterator<Item = u32> + '_ {
        seats(self.blocks.iter().map(|block| block.crossed))
    }

    pub fn blind(&mut self, viewer: ConnectionId) -> Vec<(i32, Option<Bar>)> {
        let Some(viewer) = self.viewers.remove(viewer) else {
            return Vec::new();
        };
        let mut seen: Vec<u32> = seats(viewer.seen.iter().copied()).collect();
        self.rank(&mut seen);
        let mut lost = Vec::with_capacity(seen.len());
        for seat in seen {
            let Some(tracked) = &mut self.tracked[seat as usize] else {
                continue;
            };
            tracked.seen_by.retain(|&other| other != viewer.id);
            lost.push((self.rows[seat as usize].id, tracked.boss_bar.as_deref().cloned()));
        }
        lost
    }

    pub fn settle(&mut self, seat: u32, section: [i32; 3]) {
        let at = seat as usize;
        let row = &mut self.rows[at];
        row.section = section;
        row.section_changed = true;
        row.ticking_at = None;
        let block = &mut self.blocks[at / BLOCK];
        block.strayed &= !(1 << (at % BLOCK));
        block.crossed &= !(1 << (at % BLOCK));
        self.viewers.trust(seat);
    }

    pub fn scale(&mut self, shared: &Shared, view_blocks: i32) {
        if self.reaches.hold(shared, view_blocks) {
            return;
        }
        self.reaches.view_blocks = view_blocks;
        for (range, scaled) in &mut self.reaches.ranges {
            *scaled = shared.scaled_tracking_range(*range);
        }
        for (block, rows) in self.blocks.iter_mut().zip(self.rows.chunks(BLOCK)) {
            for (reach, row) in block.reach.iter_mut().zip(rows) {
                *reach = self.reaches.squared(row.range);
            }
        }
    }
}
