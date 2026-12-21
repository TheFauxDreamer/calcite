//! The orders a task visits chunks in (`org.popcraft.chunky.iterator`). Each can start partway, after `count` chunks a
//! saved task already did.

use std::collections::{HashSet, VecDeque};
use std::path::Path;

use crate::hilbert::OFFSETS;
use crate::selection::{Pattern, Selection};

/// A chunk's position.
pub type Chunk = (i32, i32);

/// The ring pattern's width in chunks (`chunky.ringWidth`, 64 unless set).
const RING_WIDTH: i64 = 64;
const RING_CENTER_RADIUS: i64 = (RING_WIDTH - 1) / 2;
/// The strip pattern's width (`chunky.stripWidth`).
const STRIP_WIDTH: i64 = 64;

/// A pattern's walk over the selection (`ChunkIterator`).
pub enum ChunkIterator {
    Concentric(Concentric),
    Queue { chunks: VecDeque<Chunk>, total: u64, name: String },
    Loop(Loop),
    Region(Region),
    Ring(Ring),
    Spiral(Spiral),
    Strip(Strip),
}

impl ChunkIterator {
    /// `ChunkIteratorFactory.getChunkIterator`. Shapes with their own z radius only walk in loops or strips; a `world`
    /// pattern reads the world's region files first, in [`ChunkIterator::process`]. `data_dir` holds csv files.
    pub fn new(selection: &Selection, count: u64, data_dir: &Path, config_dir: &Path) -> ChunkIterator {
        let kind = selection.pattern.kind.as_str();
        if kind == "world" {
            return ChunkIterator::Queue { chunks: VecDeque::new(), total: 0, name: "world".to_owned() };
        }
        if selection.uses_z() {
            return match kind {
                "loop" => ChunkIterator::Loop(Loop::new(selection, count)),
                _ => ChunkIterator::Strip(Strip::new(selection, count)),
            };
        }
        match kind {
            "loop" => ChunkIterator::Loop(Loop::new(selection, count)),
            "spiral" => ChunkIterator::Spiral(Spiral::new(selection, count)),
            "csv" => csv(selection, count, data_dir, config_dir),
            "region" => ChunkIterator::Region(Region::new(selection, count)),
            "concentric" => ChunkIterator::Concentric(Concentric::new(selection, count)),
            "strip" => ChunkIterator::Strip(Strip::new(selection, count)),
            _ => ChunkIterator::Ring(Ring::new(selection, count)),
        }
    }

    pub fn total(&self) -> u64 {
        match self {
            ChunkIterator::Concentric(walk) => walk.total,
            ChunkIterator::Queue { total, .. } => *total,
            ChunkIterator::Loop(walk) => walk.total,
            ChunkIterator::Region(walk) => walk.total,
            ChunkIterator::Ring(walk) => walk.total,
            ChunkIterator::Spiral(walk) => walk.total,
            ChunkIterator::Strip(walk) => walk.total,
        }
    }

    /// The pattern's name, as saved with the task.
    pub fn name(&self) -> String {
        match self {
            ChunkIterator::Concentric(_) => "concentric".to_owned(),
            ChunkIterator::Queue { name, .. } => name.clone(),
            ChunkIterator::Loop(_) => "loop".to_owned(),
            ChunkIterator::Region(_) => "region".to_owned(),
            ChunkIterator::Ring(_) => "ring".to_owned(),
            ChunkIterator::Spiral(_) => "spiral".to_owned(),
            ChunkIterator::Strip(_) => "strip".to_owned(),
        }
    }
}

impl Iterator for ChunkIterator {
    type Item = Chunk;

    fn next(&mut self) -> Option<Chunk> {
        match self {
            ChunkIterator::Concentric(walk) => walk.next(),
            ChunkIterator::Queue { chunks, .. } => chunks.pop_front(),
            ChunkIterator::Loop(walk) => walk.next(),
            ChunkIterator::Region(walk) => walk.next(),
            ChunkIterator::Ring(walk) => walk.next(),
            ChunkIterator::Spiral(walk) => walk.next(),
            ChunkIterator::Strip(walk) => walk.next(),
        }
    }
}

/// `CsvChunkIterator`: `x,z` lines of `<value>.csv`, from the data folder or else the config folder.
fn csv(selection: &Selection, count: u64, data_dir: &Path, config_dir: &Path) -> ChunkIterator {
    let mut chunks = VecDeque::new();
    if let Some(value) = &selection.pattern.value {
        let file = format!("{value}.csv");
        let path = if data_dir.join(&file).exists() { data_dir.join(&file) } else { config_dir.join(&file) };
        if let Ok(text) = std::fs::read_to_string(path) {
            for line in text.lines() {
                let parts: Vec<&str> = line.split(',').collect();
                if parts.len() > 1
                    && let (Ok(x), Ok(z)) = (parts[0].parse::<i32>(), parts[1].parse::<i32>())
                    && !parts[0].starts_with('+')
                    && !parts[1].starts_with('+')
                {
                    chunks.push_back((x, z));
                }
            }
        }
    }
    let total = chunks.len() as u64;
    for _ in 0..count {
        if chunks.pop_front().is_none() {
            break;
        }
    }
    ChunkIterator::Queue { chunks, total, name: selection.pattern.name() }
}

pub struct Concentric {
    center: Chunk,
    radius: i32,
    total: u64,
    x: i32,
    z: i32,
    annulus: i32,
    span: i32,
    moved: [i32; 4],
    has_next: bool,
}

impl Concentric {
    fn new(selection: &Selection, count: u64) -> Concentric {
        let (x, z) = (selection.center_chunk_x(), selection.center_chunk_z());
        let diameter = selection.diameter_chunks_x() as u64;
        let mut walk = Concentric { center: (x, z), radius: selection.radius_chunks_x(), total: diameter * diameter, x, z, annulus: 0, span: 0, moved: [0; 4], has_next: true };
        if count > 0 {
            let mut finished = (count as f64).sqrt().floor() as i32;
            if finished % 2 == 0 {
                finished -= 1;
            }
            walk.annulus = finished / 2 + 1;
            walk.x += walk.annulus;
            walk.z += walk.annulus;
            walk.span = 2 * walk.annulus;
            let mut perimeter = count as i64 - i64::from(finished) * i64::from(finished) + 1;
            for side in 0..4 {
                let step = i64::from(walk.span).min(perimeter);
                walk.moved[side] += step as i32;
                perimeter -= step;
            }
            walk.x += walk.moved[3] - walk.moved[1];
            walk.z += walk.moved[2] - walk.moved[0];
            if walk.annulus > walk.radius {
                walk.has_next = false;
            }
        }
        walk
    }

    fn next(&mut self) -> Option<Chunk> {
        if !self.has_next {
            return None;
        }
        let chunk = (self.x, self.z);
        if self.x == self.center.0 + self.annulus && self.z == self.center.1 + self.annulus {
            self.annulus += 1;
            self.x += 1;
            self.z += 1;
            if self.annulus > self.radius {
                self.has_next = false;
            }
            self.span = 2 * self.annulus;
            self.moved = [0; 4];
        }
        if self.moved[0] < self.span {
            self.z -= 1;
            self.moved[0] += 1;
        } else if self.moved[1] < self.span {
            self.x -= 1;
            self.moved[1] += 1;
        } else if self.moved[2] < self.span {
            self.z += 1;
            self.moved[2] += 1;
        } else if self.moved[3] < self.span {
            self.x += 1;
            self.moved[3] += 1;
        }
        Some(chunk)
    }
}

pub struct Loop {
    x1: i32,
    x2: i32,
    z1: i32,
    z2: i32,
    total: u64,
    x: i32,
    z: i32,
    has_next: bool,
}

impl Loop {
    fn new(selection: &Selection, count: u64) -> Loop {
        let use_z = selection.uses_z();
        let radius_x = selection.radius_chunks_x();
        let radius_z = if use_z { selection.radius_chunks_z() } else { radius_x };
        let (cx, cz) = (selection.center_chunk_x(), selection.center_chunk_z());
        let diameter_z = if use_z { selection.diameter_chunks_z() } else { selection.diameter_chunks_x() } as i64;
        let total = (i64::from(selection.diameter_chunks_x() * diameter_z as i32)) as u64;
        let mut walk = Loop { x1: cx - radius_x, x2: cx + radius_x, z1: cz - radius_z, z2: cz + radius_z, total, x: cx - radius_x, z: cz - radius_z, has_next: true };
        if count > 0 {
            walk.x = walk.x1 + (count as i64 / diameter_z) as i32;
            walk.z = walk.z1 + (count as i64 % diameter_z) as i32;
            if walk.x > walk.x2 {
                walk.has_next = false;
            }
        }
        walk
    }

    fn next(&mut self) -> Option<Chunk> {
        if !self.has_next {
            return None;
        }
        let chunk = (self.x, self.z);
        self.z += 1;
        if self.z > self.z2 {
            self.z = self.z1;
            self.x += 1;
            if self.x > self.x2 {
                self.has_next = false;
            }
        }
        Some(chunk)
    }
}

/// One region's chunks within the selection (`RegionChunkProgress`): a whole region along the Hilbert curve, a partial
/// one row by row.
struct RegionPart {
    min: Chunk,
    size_z: i32,
    total: i32,
    full: bool,
    current: i32,
    offset: Chunk,
    has_next: bool,
}

impl RegionPart {
    fn new(region: Chunk, bounds: [i32; 4], count: u64) -> RegionPart {
        let (low_x, low_z) = (region.0 << 5, region.1 << 5);
        let (high_x, high_z) = (low_x + 31, low_z + 31);
        let [min_chunk_x, min_chunk_z, max_chunk_x, max_chunk_z] = bounds;
        let (min_x, min_z) = (low_x.max(min_chunk_x), low_z.max(min_chunk_z));
        let (max_x, max_z) = (high_x.min(max_chunk_x), high_z.min(max_chunk_z));
        let size_x = max_x - min_x + 1;
        let mut part = if min_x <= high_x && min_z <= high_z && max_x >= low_x && max_z >= low_z {
            let size_z = max_z - min_z + 1;
            let total = size_x * size_z;
            RegionPart { min: (min_x, min_z), size_z, total, full: total == 1024, current: 0, offset: (0, 0), has_next: true }
        } else {
            RegionPart { min: (min_x, min_z), size_z: 0, total: 0, full: false, current: 0, offset: (0, 0), has_next: false }
        };
        if count > 0 {
            part.current = count.min(1024) as i32;
            if !part.full && part.size_z > 0 {
                part.offset = (part.current / part.size_z, part.current % part.size_z);
            }
            if part.current >= part.total {
                part.has_next = false;
            }
        }
        part
    }

    fn next(&mut self) -> Option<Chunk> {
        if !self.has_next {
            return None;
        }
        let chunk = if self.full {
            let [x, z] = OFFSETS[self.current as usize];
            (self.min.0 + i32::from(x), self.min.1 + i32::from(z))
        } else {
            let chunk = (self.min.0 + self.offset.0, self.min.1 + self.offset.1);
            self.offset.1 += 1;
            if self.offset.1 >= self.size_z {
                self.offset.1 = 0;
                self.offset.0 += 1;
            }
            chunk
        };
        self.current += 1;
        if self.current >= self.total {
            self.has_next = false;
        }
        Some(chunk)
    }
}

pub struct Region {
    center: Chunk,
    radius: i32,
    bounds: [i32; 4],
    total: u64,
    part: Option<RegionPart>,
    region: Chunk,
    annulus: i32,
    span: i32,
    moved: [i32; 4],
    more_regions: bool,
    has_next: bool,
}

impl Region {
    fn new(selection: &Selection, count: u64) -> Region {
        let center = (selection.center_region_x(), selection.center_region_z());
        let (cx, cz, r) = (selection.center_chunk_x(), selection.center_chunk_z(), selection.radius_chunks_x());
        let diameter = selection.diameter_chunks_x() as u64;
        let mut walk = Region {
            center,
            radius: selection.radius_regions_x(),
            bounds: [cx - r, cz - r, cx + r, cz + r],
            total: diameter * diameter,
            part: None,
            region: center,
            annulus: 0,
            span: 0,
            moved: [0; 4],
            more_regions: true,
            has_next: true,
        };
        walk.part = walk.next_part(0);
        if count > 0 {
            walk.part = None;
            walk.region = center;
            walk.annulus = 0;
            walk.span = 0;
            walk.moved = [0; 4];
            walk.more_regions = true;
            walk.has_next = true;
            let mut remaining = count;
            let estimated_regions = count / 1024;
            let mut diameter_regions = (estimated_regions as f64).sqrt().floor() as i32;
            if diameter_regions % 2 == 0 {
                diameter_regions -= 1;
            }
            if diameter_regions > 2 {
                let skip = diameter_regions - 2;
                walk.annulus = skip / 2 + 1;
                walk.region.0 += walk.annulus;
                walk.region.1 += walk.annulus - 1;
                walk.span = 2 * walk.annulus;
                walk.moved[0] += 1;
                remaining = remaining.saturating_sub(i64::from(skip) as u64 * i64::from(skip) as u64 * 1024);
            }
            walk.part = walk.next_part(remaining);
            let mut left = remaining - remaining.min(walk.part.as_ref().map_or(0, |part| part.total as u64));
            while walk.part.as_ref().is_some_and(|part| !part.has_next) {
                walk.part = walk.next_part(left);
                left -= left.min(walk.part.as_ref().map_or(0, |part| part.total as u64));
            }
            if walk.part.is_none() {
                walk.has_next = false;
            }
        }
        walk
    }

    fn next_part(&mut self, count: u64) -> Option<RegionPart> {
        if !self.more_regions {
            return None;
        }
        let part = RegionPart::new(self.region, self.bounds, count);
        if self.region.0 == self.center.0 + self.annulus && self.region.1 == self.center.1 + self.annulus {
            self.annulus += 1;
            self.region.0 += 1;
            self.region.1 += 1;
            if self.annulus > self.radius {
                self.more_regions = false;
            }
            self.span = 2 * self.annulus;
            self.moved = [0; 4];
        }
        if self.moved[0] < self.span {
            self.region.1 -= 1;
            self.moved[0] += 1;
        } else if self.moved[1] < self.span {
            self.region.0 -= 1;
            self.moved[1] += 1;
        } else if self.moved[2] < self.span {
            self.region.1 += 1;
            self.moved[2] += 1;
        } else if self.moved[3] < self.span {
            self.region.0 += 1;
            self.moved[3] += 1;
        }
        Some(part)
    }

    fn next(&mut self) -> Option<Chunk> {
        if !self.has_next {
            return None;
        }
        let chunk = self.part.as_mut()?.next();
        while self.part.as_ref().is_some_and(|part| !part.has_next) {
            self.part = self.next_part(0);
        }
        if self.part.is_none() {
            self.has_next = false;
        }
        chunk
    }
}

/// One ring's chunks (`RingChunkProgress`), without the split or alternating variants, which need system properties.
struct RingPart {
    inner: i64,
    outer: i64,
    length: i64,
    side: i64,
    first_side: i64,
    total: i64,
    current: i64,
}

impl RingPart {
    fn new(inner: i64, outer: i64, count: u64) -> RingPart {
        let length = outer - inner;
        let side = 2 * outer + 1;
        let total = side * side - if inner < 0 { 0 } else { (2 * inner + 1) * (2 * inner + 1) };
        RingPart { inner, outer, length, side, first_side: side * length, total, current: (count as i64).min(total).max(0) }
    }

    fn has_next(&self) -> bool {
        self.current < self.total
    }

    fn next(&mut self) -> (i64, i64) {
        let (dx, dz) = if self.inner < 0 {
            (self.current % self.side - self.outer, self.current / self.side - self.outer)
        } else {
            let mirrored = self.current >= self.total / 2;
            let step = if mirrored { self.current - self.total / 2 } else { self.current };
            let sign = if mirrored { -1 } else { 1 };
            if step < self.first_side {
                (sign * (step / self.length - self.outer), sign * (-self.inner - 1 - step % self.length))
            } else {
                let turn = step - self.first_side;
                (sign * (self.inner + 1 + turn % self.length), sign * (turn / self.length - self.inner))
            }
        };
        self.current += 1;
        (dx, dz)
    }
}

pub struct Ring {
    center: Chunk,
    radius: i64,
    total: u64,
    part: Option<RingPart>,
    ring: i64,
    has_next: bool,
}

impl Ring {
    fn new(selection: &Selection, count: u64) -> Ring {
        let diameter = selection.diameter_chunks_x() as u64;
        let mut walk = Ring {
            center: (selection.center_chunk_x(), selection.center_chunk_z()),
            radius: i64::from(selection.radius_chunks_x()),
            total: diameter * diameter,
            part: None,
            ring: 0,
            has_next: true,
        };
        walk.part = walk.next_part(0);
        if count > 0 {
            let skip = count.min(walk.total);
            let completed = ((skip as f64).sqrt() as i64 - 1) / 2;
            walk.ring = if completed < RING_CENTER_RADIUS { 0 } else { (completed - RING_CENTER_RADIUS) / RING_WIDTH + 1 };
            let edge = RING_CENTER_RADIUS + (walk.ring - 1) * RING_WIDTH;
            let skipped = if walk.ring == 0 { 0 } else { ((2 * edge + 1) * (2 * edge + 1)) as u64 };
            walk.part = walk.next_part(skip - skipped);
            if walk.part.as_ref().is_none_or(|part| !part.has_next()) {
                walk.has_next = false;
            }
        }
        walk
    }

    fn next_part(&mut self, count: u64) -> Option<RingPart> {
        let inner = if self.ring == 0 { -1 } else { RING_CENTER_RADIUS + (self.ring - 1) * RING_WIDTH };
        if inner >= self.radius {
            return None;
        }
        let outer = (RING_CENTER_RADIUS + self.ring * RING_WIDTH).min(self.radius);
        self.ring += 1;
        Some(RingPart::new(inner, outer, count))
    }

    fn next(&mut self) -> Option<Chunk> {
        if !self.has_next {
            return None;
        }
        let (dx, dz) = self.part.as_mut()?.next();
        while self.part.as_ref().is_some_and(|part| !part.has_next()) {
            self.part = self.next_part(0);
        }
        if self.part.is_none() {
            self.has_next = false;
        }
        Some((self.center.0 + dx as i32, self.center.1 + dz as i32))
    }
}

pub struct Spiral {
    stop: Chunk,
    total: u64,
    x: i32,
    z: i32,
    span: i32,
    span_count: i32,
    span_progress: i32,
    direction: i32,
    has_next: bool,
}

impl Spiral {
    fn new(selection: &Selection, count: u64) -> Spiral {
        let radius = selection.radius_chunks_x();
        let (x, z) = (selection.center_chunk_x(), selection.center_chunk_z());
        let diameter = selection.diameter_chunks_x() as u64;
        let mut walk = Spiral { stop: (x + radius, z + radius), total: diameter * diameter, x, z, span: 1, span_count: 0, span_progress: 0, direction: 0, has_next: true };
        if count > 0 {
            let mut finished = (count as f64).sqrt().floor() as i32;
            if finished % 2 == 0 {
                finished -= 1;
            }
            walk.span = finished;
            walk.span_count = 1;
            walk.direction = 1;
            let radius_finished = finished / 2;
            walk.x += radius_finished + 1;
            walk.z += radius_finished;
            let mut perimeter = count as i64 - i64::from(finished) * i64::from(finished);
            let mut spanned = i64::from(walk.span).min(perimeter);
            walk.z -= spanned as i32;
            if spanned == i64::from(walk.span) {
                walk.span += 1;
                walk.span_count = 0;
                walk.direction = 2;
            } else {
                walk.span_progress += spanned as i32;
            }
            perimeter -= spanned;
            spanned = i64::from(walk.span).min(perimeter);
            walk.x -= spanned as i32;
            if spanned == i64::from(walk.span) {
                walk.span_count = 1;
                walk.direction = 3;
            } else {
                walk.span_progress += spanned as i32;
            }
            perimeter -= spanned;
            spanned = i64::from(walk.span).min(perimeter);
            walk.z += spanned as i32;
            if spanned == i64::from(walk.span) {
                walk.span += 1;
                walk.span_count = 0;
                walk.direction = 0;
            } else {
                walk.span_progress += spanned as i32;
            }
            perimeter -= spanned;
            spanned = i64::from(walk.span).min(perimeter);
            walk.x += spanned as i32;
            if spanned == i64::from(walk.span) {
                walk.span_count = 1;
                walk.direction = 1;
            } else {
                walk.span_progress += spanned as i32;
            }
            if walk.x > walk.stop.0 {
                walk.has_next = false;
            }
        }
        walk
    }

    fn next(&mut self) -> Option<Chunk> {
        if !self.has_next {
            return None;
        }
        let chunk = (self.x, self.z);
        if (self.x, self.z) == self.stop {
            self.has_next = false;
        }
        if self.span_count == 2 {
            self.span_count = 0;
            self.span += 1;
        }
        match self.direction {
            0 => self.x += 1,
            1 => self.z -= 1,
            2 => self.x -= 1,
            _ => self.z += 1,
        }
        self.span_progress += 1;
        if self.span_progress == self.span {
            self.span_progress = 0;
            self.span_count += 1;
            self.direction = if self.direction == 3 { 0 } else { self.direction + 1 };
        }
        Some(chunk)
    }
}

pub struct Strip {
    min: Chunk,
    size_x: i64,
    size_z: i64,
    total: u64,
    current: i64,
}

impl Strip {
    fn new(selection: &Selection, count: u64) -> Strip {
        let use_z = selection.uses_z();
        let min = (selection.center_chunk_x() - selection.radius_chunks_x(), selection.center_chunk_z() - if use_z { selection.radius_chunks_z() } else { selection.radius_chunks_x() });
        let size_x = i64::from(selection.diameter_chunks_x());
        let size_z = i64::from(if use_z { selection.diameter_chunks_z() } else { selection.diameter_chunks_x() });
        Strip { min, size_x, size_z, total: (size_x * size_z) as u64, current: count as i64 }
    }

    fn next(&mut self) -> Option<Chunk> {
        if self.current as u64 >= self.total {
            return None;
        }
        let strip_size = STRIP_WIDTH * self.size_z;
        let strip_x = self.current / strip_size * STRIP_WIDTH;
        let offset = self.current % strip_size;
        let width = STRIP_WIDTH.min(self.size_x - strip_x);
        self.current += 1;
        Some(((i64::from(self.min.0) + strip_x + offset % width) as i32, (i64::from(self.min.1) + offset / width) as i32))
    }
}

/// `WorldChunkIterator.process`: the chunks the world's region files hold within the selection's regions, full ones and
/// partial ones enclosed by full ones, in the Hilbert order of each region. They are also written to
/// `<world path>.csv` in the data folder, which the saved task names.
pub fn world_chunks(selection: &Selection, region_dir: &Path, data_dir: &Path, force_load_existing: bool) -> Option<(VecDeque<Chunk>, String)> {
    let use_z = selection.uses_z();
    let (crx, crz) = (selection.center_region_x(), selection.center_region_z());
    let (rrx, rrz) = (selection.radius_regions_x(), if use_z { selection.radius_regions_z() } else { selection.radius_regions_x() });
    let (ccx, ccz) = (selection.center_chunk_x(), selection.center_chunk_z());
    let (rcx, rcz) = (selection.radius_chunks_x(), if use_z { selection.radius_chunks_z() } else { selection.radius_chunks_x() });
    let in_bounds = |(x, z): Chunk| x >= ccx - rcx && x <= ccx + rcx && z >= ccz - rcz && z <= ccz + rcz;
    let save_name = selection.world.split_once(':').map_or(selection.world.as_str(), |(_, path)| path).to_owned();
    let mut chunks = VecDeque::new();
    let mut save = String::new();
    let mut add = |chunk: Chunk, chunks: &mut VecDeque<Chunk>| {
        chunks.push_back(chunk);
        save.push_str(&format!("{},{}\n", chunk.0, chunk.1));
    };
    let mut full: HashSet<Chunk> = HashSet::new();
    let mut partial: Vec<Chunk> = Vec::new();
    let entries = std::fs::read_dir(region_dir).ok()?;
    let mut regions: Vec<(i32, i32, std::path::PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some((x, z)) = crate::region::region_of_file(&name)
            && x >= crx - rrx
            && x <= crx + rrx
            && z >= crz - rrz
            && z <= crz + rrz
        {
            regions.push((x, z, entry.path()));
        }
    }
    for (rx, rz, path) in regions {
        let statuses = crate::region::chunk_statuses(&path);
        for [ox, oz] in OFFSETS {
            let chunk = ((rx << 5) + i32::from(ox), (rz << 5) + i32::from(oz));
            let Some((status, retrogen_target)) = statuses.get(&chunk) else {
                continue;
            };
            if status == "minecraft:empty" || status == "empty" {
                continue;
            }
            let is_full = |status: &str| status == "minecraft:full" || status == "full";
            let complete = is_full(status) || retrogen_target.as_deref().is_some_and(is_full);
            if !force_load_existing {
                if complete {
                    full.insert(chunk);
                } else if !partial.contains(&chunk) {
                    partial.push(chunk);
                }
            }
            if (complete || force_load_existing) && in_bounds(chunk) {
                add(chunk, &mut chunks);
            }
        }
    }
    let neighbors = |(x, z): Chunk| (x - 1..=x + 1).flat_map(move |nx| (z - 1..=z + 1).map(move |nz| (nx, nz))).filter(move |&other| other != (x, z));
    let partial_set: HashSet<Chunk> = partial.iter().copied().collect();
    let mut exterior: HashSet<Chunk> = HashSet::new();
    let mut queue: VecDeque<Chunk> = VecDeque::new();
    for &chunk in &partial {
        if neighbors(chunk).any(|other| !full.contains(&other) && !partial_set.contains(&other)) {
            exterior.insert(chunk);
            queue.push_back(chunk);
        }
    }
    while let Some(chunk) = queue.pop_front() {
        for other in neighbors(chunk) {
            if partial_set.contains(&other) && exterior.insert(other) {
                queue.push_back(other);
            }
        }
    }
    for &chunk in &partial {
        if !exterior.contains(&chunk) && in_bounds(chunk) {
            add(chunk, &mut chunks);
        }
    }
    std::fs::write(data_dir.join(format!("{save_name}.csv")), save).ok()?;
    Some((chunks, Pattern { kind: "csv".to_owned(), value: Some(save_name) }.name()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn selection(radius: f64, pattern: &str) -> Selection {
        let mut selection = Selection::new("minecraft:overworld");
        selection.radius_x = radius;
        selection.radius_z = radius;
        selection.pattern = Pattern::of(pattern);
        selection
    }

    #[test]
    fn every_pattern_visits_every_chunk_once() {
        for pattern in ["concentric", "loop", "spiral", "region", "strip", "ring"] {
            let selection = selection(600.0, pattern);
            let walk = ChunkIterator::new(&selection, 0, Path::new("."), Path::new("."));
            let total = walk.total();
            let chunks: Vec<Chunk> = walk.collect();
            let unique: HashSet<Chunk> = chunks.iter().copied().collect();
            assert_eq!(chunks.len() as u64, total, "{pattern}");
            assert_eq!(unique.len(), chunks.len(), "{pattern}");
        }
    }

    #[test]
    fn a_continued_walk_picks_up_where_it_left_off() {
        for pattern in ["concentric", "loop", "spiral", "strip", "ring"] {
            let selection = selection(300.0, pattern);
            let all: Vec<Chunk> = ChunkIterator::new(&selection, 0, Path::new("."), Path::new(".")).collect();
            for count in [0, 1, 50, 361, all.len() as u64 - 1] {
                let rest: Vec<Chunk> = ChunkIterator::new(&selection, count, Path::new("."), Path::new(".")).collect();
                assert_eq!(rest, all[count as usize..].to_vec(), "{pattern} from {count}");
            }
        }
    }
}
