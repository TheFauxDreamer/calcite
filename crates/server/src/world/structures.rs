use std::sync::{Arc, Mutex, RwLock, RwLockReadGuard, RwLockWriteGuard};

use calcite_nbt::Compound;
use calcite_structures::definition::{structure_tag, structures};
use calcite_structures::geometry::BoundingBox;
use calcite_structures::place::StartStore;
use calcite_structures::{Beardifier, References, StructureStart, add_references, save_structures};

pub type ChunkPos = (i32, i32);

const TAG_PREFIX: char = '#';

#[derive(Clone)]
pub struct SharedStart {
    pub structure: usize,
    pub source: [i32; 2],
    bb: BoundingBox,
    start: Arc<RwLock<StructureStart>>,
}

impl SharedStart {
    fn new(start: StructureStart) -> SharedStart {
        SharedStart { structure: start.structure, source: start.chunk, bb: start.bounding_box(), start: Arc::new(RwLock::new(start)) }
    }

    pub fn read(&self) -> RwLockReadGuard<'_, StructureStart> {
        self.start.read().expect("a structure start was poisoned by a panicking generation step")
    }

    pub fn write(&self) -> RwLockWriteGuard<'_, StructureStart> {
        self.start.write().expect("a structure start was poisoned by a panicking generation step")
    }

    pub fn bounding_box(&self) -> BoundingBox {
        self.bb
    }

    pub fn is_valid(&self) -> bool {
        self.read().is_valid()
    }

    fn order(&self) -> usize {
        Arc::as_ptr(&self.start) as usize
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Inside {
    Piece,
    Start,
}

#[derive(Default)]
pub struct StructureStore {
    starts: crate::world::pos_hash::PosMap<ChunkPos, Vec<SharedStart>>,
    references: crate::world::pos_hash::PosMap<ChunkPos, References>,
    stored: Mutex<crate::world::pos_hash::PosMap<ChunkPos, Vec<SharedStart>>>,
    missed: Mutex<Vec<ChunkPos>>,
}

impl StructureStore {
    pub fn insert(&mut self, pos: ChunkPos, starts: Vec<StructureStart>, references: References) {
        self.set_starts(pos, starts);
        self.references.insert(pos, references);
    }

    pub fn set_starts(&mut self, pos: ChunkPos, starts: Vec<StructureStart>) {
        self.stored_mut().remove(&pos);
        self.starts.insert(pos, starts.into_iter().map(SharedStart::new).collect());
    }

    pub fn merge_starts(&mut self, pos: ChunkPos, starts: Vec<StructureStart>) {
        let kept = self.starts.entry(pos).or_default();
        for mut start in starts {
            match kept.iter().position(|existing| existing.read().structure == start.structure) {
                Some(index) => {
                    start.references = kept[index].read().references;
                    kept[index] = SharedStart::new(start);
                }
                None => kept.push(SharedStart::new(start)),
            }
        }
    }

    #[cfg(test)]
    pub fn add_start(&mut self, pos: ChunkPos, start: StructureStart) {
        self.starts.entry(pos).or_default().push(SharedStart::new(start));
    }

    pub fn set_references(&mut self, pos: ChunkPos, references: References) {
        self.references.insert(pos, references);
    }

    pub fn remove(&mut self, pos: ChunkPos) {
        self.starts.remove(&pos);
        self.references.remove(&pos);
    }

    pub fn start_for(&self, pos: ChunkPos, structure: usize) -> Option<SharedStart> {
        self.starts.get(&pos)?.iter().find(|start| start.structure == structure).cloned()
    }

    pub fn valid_references(&self, pos: ChunkPos) -> Vec<(usize, i32)> {
        let starts = self.starts.get(&pos).into_iter().flatten();
        starts.filter(|start| start.is_valid()).map(|start| (start.structure, start.read().references)).collect()
    }

    pub fn references(&self, pos: ChunkPos) -> Option<&References> {
        self.references.get(&pos)
    }

    pub fn lacks_references(&self, pos: ChunkPos) -> bool {
        self.references.get(&pos).is_none_or(|references| references.structures().next().is_none())
    }

    pub fn create_references(&self, (x, z): ChunkPos) -> References {
        let mut references = self.references.get(&(x, z)).cloned().unwrap_or_default();
        add_references(&mut references, [x, z], |[source_x, source_z]| {
            self.starts
                .get(&(source_x, source_z))
                .into_iter()
                .flatten()
                .map(|start| (start.structure, start.bb))
        });
        references
    }

    pub fn referenced(&self, pos: ChunkPos) -> Referenced {
        let Some(references) = self.references.get(&pos) else {
            return Referenced(Vec::new());
        };
        let mut found: Vec<SharedStart> = references
            .structures()
            .flat_map(|(structure, sources)| sources.map(move |source| (structure, source)))
            .filter_map(|(structure, [x, z])| {
                self.starts.get(&(x, z))?.iter().find(|start| start.structure == structure).cloned()
            })
            .collect();
        found.sort_by_key(SharedStart::order);
        Referenced(found)
    }

    pub fn save(&self, (x, z): ChunkPos) -> Compound {
        let guards: Vec<_> = self.starts.get(&(x, z)).into_iter().flatten().map(SharedStart::read).collect();
        let empty = References::default();
        let references = self.references.get(&(x, z)).unwrap_or(&empty);
        save_structures([x, z], guards.iter().map(|guard| &**guard), references)
    }

    pub fn has_valid_start(&self, pos: ChunkPos) -> bool {
        self.starts.get(&pos).is_some_and(|starts| starts.iter().any(SharedStart::is_valid))
    }

    pub fn has_starts(&self, pos: ChunkPos) -> bool {
        self.starts.get(&pos).is_some_and(|starts| !starts.is_empty())
    }

    pub fn debug_boxes(&self, pos: ChunkPos) -> Vec<([i32; 6], Vec<[i32; 6]>)> {
        let corners = |bb: BoundingBox| [bb.min_x, bb.min_y, bb.min_z, bb.max_x, bb.max_y, bb.max_z];
        let starts = self.starts.get(&pos).into_iter().flatten().filter(|start| start.is_valid());
        starts.map(|start| (corners(start.bb), start.read().pieces.iter().map(|piece| corners(piece.bb)).collect())).collect()
    }

    pub fn referenced_at(&self, [x, _, z]: [i32; 3]) -> Vec<usize> {
        self.references.get(&(x >> 4, z >> 4)).map_or_else(Vec::new, |references| references.structures().map(|(structure, _)| structure).collect())
    }

    pub fn inside(&self, [x, y, z]: [i32; 3], structure: usize, inside: Inside, read: &dyn Fn(ChunkPos) -> Vec<StructureStart>) -> bool {
        let Some(references) = self.references.get(&(x >> 4, z >> 4)) else {
            return false;
        };
        let holds = |start: &SharedStart| {
            start.structure == structure
                && match inside {
                    Inside::Piece => start.read().pieces.iter().any(|piece| piece.bb.is_inside([x, y, z])),
                    Inside::Start => start.read().is_valid() && start.bb.is_inside([x, y, z]),
                }
        };
        references.for_structure(structure).any(|[source_x, source_z]| match self.starts.get(&(source_x, source_z)) {
            Some(held) => held.iter().any(holds),
            None => self.stored_starts((source_x, source_z), read).iter().any(holds),
        })
    }

    pub fn take_missed(&mut self) -> Vec<ChunkPos> {
        std::mem::take(self.missed.get_mut().expect("the missed structure chunks were poisoned by a panicking reader"))
    }

    fn stored_starts(&self, pos: ChunkPos, read: &dyn Fn(ChunkPos) -> Vec<StructureStart>) -> Vec<SharedStart> {
        let mut missed = self.missed.lock().expect("the missed structure chunks were poisoned by a panicking reader");
        if !missed.contains(&pos) {
            missed.push(pos);
        }
        drop(missed);
        let mut stored = self.stored.lock().expect("the stored structure starts were poisoned by a panicking reader");
        if let Some(starts) = stored.get(&pos) {
            return starts.clone();
        }
        if stored.len() >= crate::world::chunk_map::RULES.cache.stored_structure_chunks {
            stored.clear();
        }
        let starts: Vec<SharedStart> = read(pos).into_iter().map(SharedStart::new).collect();
        stored.insert(pos, starts.clone());
        starts
    }

    fn stored_mut(&mut self) -> &mut crate::world::pos_hash::PosMap<ChunkPos, Vec<SharedStart>> {
        self.stored.get_mut().expect("the stored structure starts were poisoned by a panicking reader")
    }
}

#[derive(Clone, Copy)]
pub struct StructureProbe<'a> {
    dimension: &'a str,
    generator: Option<&'static str>,
    store: &'a StructureStore,
    link: Option<&'a super::chunk_link::ChunkLink>,
    reporter: &'a super::chunk_report::ChunkReporter,
}

impl StructureProbe<'_> {
    fn inside(&self, pos: [i32; 3], structure: usize, inside: Inside) -> bool {
        let read = |source: ChunkPos| self.link.map_or_else(Vec::new, |link| link.scan_starts(source, (self.dimension, self.generator), self.reporter));
        self.store.inside(pos, structure, inside, &read)
    }

    pub fn has_piece_of(&self, pos: [i32; 3], entries: &[&str]) -> bool {
        self.store
            .referenced_at(pos)
            .into_iter()
            .filter(|&structure| entries.iter().any(|entry| structure_listed(structure, entry)))
            .fold(false, |found, structure| self.inside(pos, structure, Inside::Piece) | found)
    }
}

pub struct Referenced(Vec<SharedStart>);

impl Referenced {
    pub fn beardifier(&self, (x, z): ChunkPos, references: &References) -> Beardifier {
        let guards: Vec<_> = self.0.iter().map(SharedStart::read).collect();
        Beardifier::for_structures_in_chunk([x, z], references, |structure, source| {
            guards.iter().find(|start| start.structure == structure && start.chunk == source).map(|start| &**start)
        })
    }
}

impl StartStore for Referenced {
    fn with_start(&mut self, structure: usize, chunk: [i32; 2], place: &mut dyn FnMut(&mut StructureStart)) {
        if let Some(start) = self.0.iter().find(|start| start.structure == structure && start.source == chunk) {
            place(&mut start.write());
        }
    }
}

impl super::Level {
    pub fn has_structure_starts(&self, chunk: ChunkPos) -> bool {
        self.structures.has_starts(chunk)
    }

    pub fn structure_debug_boxes(&self, chunk: ChunkPos) -> Vec<([i32; 6], Vec<[i32; 6]>)> {
        self.structures.debug_boxes(chunk)
    }

    pub fn load_missed_starts(&mut self) {
        for pos in self.structures.take_missed() {
            self.load_now(pos, super::chunk_map::ChunkStatus::StructureStarts);
        }
    }

    pub fn structures_at(&self, pos: [i32; 3]) -> Vec<usize> {
        self.structures.referenced_at(pos)
    }

    fn structure_probe(&self) -> StructureProbe<'_> {
        StructureProbe { dimension: &self.name, generator: self.generator.data_fix_name(), store: &self.structures, link: self.link.as_ref(), reporter: &self.reporter }
    }

    pub fn structure_probe_and_random(&mut self) -> (StructureProbe<'_>, &mut super::LevelRandom) {
        let probe = StructureProbe { dimension: &self.name, generator: self.generator.data_fix_name(), store: &self.structures, link: self.link.as_ref(), reporter: &self.reporter };
        (probe, &mut self.random)
    }

    pub fn inside_structure(&self, pos: [i32; 3], structure: usize, inside: Inside) -> bool {
        self.structure_probe().inside(pos, structure, inside)
    }

    pub fn structures_with_piece_at(&self, pos: [i32; 3]) -> Vec<usize> {
        self.structures_at(pos).into_iter().filter(|&structure| self.inside_structure(pos, structure, Inside::Piece)).collect()
    }

    pub fn has_structure_piece_of(&self, pos: [i32; 3], entries: &[&str]) -> bool {
        self.structure_probe().has_piece_of(pos, entries)
    }

    pub fn has_structure_piece_among(&self, pos: [i32; 3], structures: &[u16]) -> bool {
        self.structures_at(pos).into_iter().any(|structure| {
            structures.contains(&(structure as u16)) && self.inside_structure(pos, structure, Inside::Piece)
        })
    }
}

pub fn structure_listed(structure: usize, entry: &str) -> bool {
    match entry.strip_prefix(TAG_PREFIX) {
        Some(tag) => structure_tag(tag).is_some_and(|members| members.iter().any(|&member| usize::from(member) == structure)),
        None => structures()[structure].name == entry,
    }
}
