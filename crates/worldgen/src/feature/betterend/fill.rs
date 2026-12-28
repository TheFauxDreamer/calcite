//! `SDF.fillRecursive` and its siblings: finds a shape's blocks, lets the feature change them, and places them.

use calcite_data::{BlockState, Direction};

use super::sdf::Sdf;
use super::zone::Zone;
use crate::biome::Biome;
use crate::feature::blocks::relative;
use crate::feature::java_set::{PosMap, PosSet};
use crate::feature::level::FeatureLevel;
use crate::feature::traits::can_be_replaced;

/// `BlocksHelper.SET_SILENT`.
pub const SILENT: u32 = 18;

/// `BlocksHelper.setWithoutUpdate`.
pub fn set<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3], state: BlockState) {
    level.set_block(random, position, state, SILENT);
}

#[derive(Default)]
struct Found {
    entries: Vec<([i32; 3], BlockState)>,
    blocks: PosMap<usize>,
    added: PosMap<usize>,
}

impl Found {
    fn create(&mut self, position: [i32; 3], state: BlockState) -> usize {
        self.entries.push((position, state));
        let entry = self.entries.len() - 1;
        self.blocks.put(position, entry);
        entry
    }

    /// The entries of a map, by height and then in Java's order.
    fn sorted(&self, map: &PosMap<usize>) -> Vec<usize> {
        let mut listed: Vec<usize> = map.values().collect();
        listed.sort_by_key(|&entry| self.entries[entry].0[1]);
        listed
    }
}

/// BCLib's `PosInfo`: one block of a shape that is being filled in, among the others.
pub struct Info<'f> {
    found: &'f mut Found,
    entry: usize,
    biomes: &'f dyn Fn([i32; 3]) -> Biome,
}

impl Info<'_> {
    pub fn position(&self) -> [i32; 3] {
        self.found.entries[self.entry].0
    }

    pub fn state(&self) -> BlockState {
        self.found.entries[self.entry].1
    }

    pub fn set_state(&mut self, state: BlockState) {
        self.found.entries[self.entry].1 = state;
    }

    pub fn at(&self, position: [i32; 3]) -> BlockState {
        let entry = self.found.blocks.get(position).or_else(|| self.found.added.get(position));
        entry.map_or(BlockState::AIR, |entry| self.found.entries[entry].1)
    }

    pub fn beside(&self, direction: Direction) -> BlockState {
        self.at(direction.relative(self.position()))
    }

    /// The biome the level has here.
    pub fn biome(&self) -> Biome {
        (self.biomes)(self.position())
    }

    pub fn above(&self) -> BlockState {
        self.beside(Direction::Up)
    }

    pub fn below(&self) -> BlockState {
        self.beside(Direction::Down)
    }

    /// `getState(Direction, int)`, which leaves out what `add` put in place outside the shape.
    pub fn towards(&self, direction: Direction, distance: i32) -> BlockState {
        let entry = self.found.blocks.get(relative(self.position(), direction, distance));
        entry.map_or(BlockState::AIR, |entry| self.found.entries[entry].1)
    }

    /// `setState(BlockPos, BlockState)`, for a block the shape already has.
    pub fn set_at(&mut self, position: [i32; 3], state: BlockState) {
        if let Some(entry) = self.found.blocks.get(position) {
            self.found.entries[entry].1 = state;
        }
    }

    /// `setBlockPos`: a block beside the shape, placed after it.
    pub fn add(&mut self, position: [i32; 3], state: BlockState) {
        let entry = self.found.create(position, state);
        self.found.added.put(position, entry);
    }
}

type Post<'a, L> = Box<dyn FnMut(&mut Info<'_>, &mut <L as FeatureLevel>::Random) -> BlockState + 'a>;

/// A shape with how it is filled in.
pub struct Fill<'a, L: FeatureLevel> {
    shape: Sdf<'a>,
    replace: Box<dyn Fn(BlockState) -> bool + 'a>,
    ignore: Option<Box<dyn Fn(BlockState) -> bool + 'a>>,
    zone: Option<Zone>,
    posts: Vec<Post<'a, L>>,
}

impl<'a, L: FeatureLevel> Fill<'a, L> {
    pub fn new(shape: Sdf<'a>) -> Fill<'a, L> {
        Fill { shape, replace: Box::new(can_be_replaced), ignore: None, zone: None, posts: Vec::new() }
    }

    pub fn replacing(mut self, replace: impl Fn(BlockState) -> bool + 'a) -> Self {
        self.replace = Box::new(replace);
        self
    }

    /// `fillRecursiveIgnore`: blocks the shape grows through and leaves as they are.
    pub fn ignoring(mut self, ignore: impl Fn(BlockState) -> bool + 'a) -> Self {
        self.ignore = Some(Box::new(ignore));
        self
    }

    pub fn within(mut self, zone: Zone) -> Self {
        self.zone = Some(zone);
        self
    }

    pub fn post(mut self, post: impl FnMut(&mut Info<'_>, &mut L::Random) -> BlockState + 'a) -> Self {
        self.posts.push(Box::new(post));
        self
    }

    fn may_write(&self, position: [i32; 3]) -> bool {
        self.zone.is_none_or(|zone| zone.contains(position))
    }

    /// `fillRecursive` and `fillRecursiveIgnore`: everything of the shape that hangs together with the start.
    pub fn from(self, level: &mut L, random: &mut L::Random, start: [i32; 3]) {
        let mut found = Found::default();
        let mut done = PosSet::default();
        let mut ends = PosSet::default();
        let mut next = PosSet::default();
        ends.insert([0; 3]);
        while !ends.is_empty() {
            for center in ends.iter() {
                for direction in Direction::ALL {
                    let local = direction.relative(center);
                    let position = std::array::from_fn(|axis| start[axis] + local[axis]);
                    if !self.may_write(position) || done.contains(local) {
                        continue;
                    }
                    let state = level.block(position);
                    let ignored = self.ignore.as_ref().is_some_and(|ignore| ignore(state));
                    if !ignored && !(self.replace)(state) {
                        continue;
                    }
                    let inside = self.shape.distance(local.map(|axis| axis as f32), random) < 0.0;
                    if !inside {
                        continue;
                    }
                    let own = match self.ignore {
                        Some(_) if ignored => state,
                        Some(_) => self.shape.block(local),
                        None => self.shape.block(position),
                    };
                    found.create(position, own);
                    next.insert(local);
                }
            }
            for end in ends.iter() {
                done.insert(end);
            }
            ends.clear();
            for end in next.iter() {
                ends.insert(end);
            }
            next.clear();
        }
        self.place(level, random, found);
    }

    /// `fillArea`: everything of the shape between two corners, both given as the box's own edges.
    pub fn area(mut self, level: &mut L, random: &mut L::Random, center: [i32; 3], min: [f64; 3], max: [f64; 3]) {
        let mut found = Found::default();
        let range = |axis: usize| (min[axis] as i32..).take_while(move |&at| f64::from(at) <= max[axis]);
        for y in range(1) {
            for x in range(0) {
                for z in range(2) {
                    let position = [x, y, z];
                    if !(self.replace)(level.block(position)) {
                        continue;
                    }
                    let local = std::array::from_fn(|axis| (position[axis] - center[axis]) as f32);
                    if self.shape.distance(local, random) < 0.0 {
                        found.create(position, self.shape.block(position));
                    }
                }
            }
        }
        self.zone = None;
        self.place(level, random, found);
    }

    fn change(&mut self, level: &L, random: &mut L::Random, found: &mut Found, listed: &[usize]) {
        let biomes = |position| level.biome(position);
        for post in &mut self.posts {
            for &entry in listed {
                let state = post(&mut Info { found, entry, biomes: &biomes }, random);
                found.entries[entry].1 = state;
            }
        }
    }

    fn place(mut self, level: &mut L, random: &mut L::Random, mut found: Found) {
        let shape = found.sorted(&found.blocks);
        if shape.is_empty() {
            return;
        }
        self.change(level, random, &mut found, &shape);
        for entry in shape {
            let (position, state) = found.entries[entry];
            level.set_block(random, position, state, SILENT);
        }
        let added = found.sorted(&found.added);
        self.change(level, random, &mut found, &added);
        for entry in added {
            let (position, state) = found.entries[entry];
            if self.may_write(position) && (self.replace)(level.block(position)) {
                level.set_block(random, position, state, SILENT);
            }
        }
    }
}
