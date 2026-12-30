use crate::affected::rows_mask;
use crate::cells::{Cells, at_least, gather, scatter, set_bits, write_level};
use crate::chunk::{ChunkBlocks, ChunkCache, LightChunkGetter};
use crate::engine::{LayerKind, LightEngine};
use crate::hash::NodeMap;
use crate::occlusion::{opacity, shape_occludes};
use crate::passage::{CELL_WORDS, KnownPassages, Passage, Passages};
use crate::pos::{Direction, Node, index_neighbor, section_node, section_x, section_y, section_z};
use crate::queue::{from_level, is_increase_from_emission, propagates};

const MISSING: u32 = u32::MAX;
const UNKNOWN: u32 = u32::MAX - 1;
const KEPT_AREAS: usize = 96;
const LEVELS: usize = 16;
const ROWS_IN_WORD: usize = 4;
const WEST_EDGE: u64 = 0x0001_0001_0001_0001;
const EAST_EDGE: u64 = WEST_EDGE << 15;

struct Area {
    node: i64,
    slot: u32,
    around: [u32; 6],
    loaded: u64,
    changed: u64,
    levels: [[u64; 4]; CELL_WORDS],
    raised: [u64; CELL_WORDS],
    passages: Passages,
    current: Cells,
    next: Cells,
    targets: Cells,
}

impl Area {
    #[inline(always)]
    fn write(&mut self, word: usize, cells: u64, level: u8) {
        write_level(&mut self.levels[word], cells, level);
        self.raised[word] = if self.changed >> word & 1 == 0 { cells } else { self.raised[word] | cells };
        self.changed |= 1 << word;
    }
}

#[derive(Default)]
pub(crate) struct Flood {
    areas: Vec<Box<Area>>,
    used: usize,
    index: NodeMap<u32>,
    active: Vec<u32>,
    next: Vec<u32>,
    targeted: Vec<u32>,
    later: [Vec<(u32, u16)>; LEVELS],
}

struct Relaxed {
    area: u32,
    index: usize,
    direction: Direction,
    level: u8,
}

impl Flood {
    fn enter<K: LayerKind, G: LightChunkGetter>(
        &mut self,
        engine: &mut LightEngine<K>,
        (chunks, known): (&mut ChunkCache<G>, &mut KnownPassages),
        node: i64,
    ) -> u32 {
        if let Some(&area) = self.index.get(&node) {
            return area;
        }
        let Some(slot) = engine.storage.slot(node) else {
            self.index.insert(node, MISSING);
            return MISSING;
        };
        let passages = match chunks.chunk_at(section_x(node), section_z(node)).0 {
            None => Passages::all(Passage::Closed),
            Some(blocks) => match usize::try_from(section_y(node) - blocks.min_section_y()) {
                Ok(section) if section < blocks.section_count() && !blocks.has_only_air(section) => known.of(node, blocks, section),
                _ => Passages::all(Passage::Open),
            },
        };
        let place = self.used as u32;
        match self.areas.get_mut(self.used) {
            Some(free) => {
                (free.node, free.slot, free.around) = (node, slot, [UNKNOWN; 6]);
                (free.loaded, free.changed) = (0, 0);
                free.passages = passages;
            }
            None => self.areas.push(Box::new(Area {
                node,
                slot,
                around: [UNKNOWN; 6],
                loaded: 0,
                changed: 0,
                levels: [[0; 4]; CELL_WORDS],
                raised: [0; CELL_WORDS],
                passages,
                current: Cells::NONE,
                next: Cells::NONE,
                targets: Cells::NONE,
            })),
        }
        self.used += 1;
        self.index.insert(node, place);
        place
    }

    #[inline(always)]
    fn beside<K: LayerKind, G: LightChunkGetter>(
        &mut self,
        engine: &mut LightEngine<K>,
        world: (&mut ChunkCache<G>, &mut KnownPassages),
        area: u32,
        direction: Direction,
    ) -> u32 {
        let known = self.areas[area as usize].around[direction.ordinal()];
        if known != UNKNOWN {
            return known;
        }
        let node = self.areas[area as usize].node;
        let [dx, dy, dz] = direction.step();
        let other = self.enter(engine, world, section_node(section_x(node) + dx, section_y(node) + dy, section_z(node) + dz));
        self.areas[area as usize].around[direction.ordinal()] = other;
        if other != MISSING {
            self.areas[other as usize].around[direction.opposite().ordinal()] = area;
        }
        other
    }

    fn level<K>(&mut self, engine: &LightEngine<K>, area: u32, index: usize) -> u8 {
        let word = self.word(engine, area, index >> 6);
        let bit = index & 63;
        (word[0] >> bit & 1 | (word[1] >> bit & 1) << 1 | (word[2] >> bit & 1) << 2 | (word[3] >> bit & 1) << 3) as u8
    }

    #[inline(always)]
    fn word<K>(&mut self, engine: &LightEngine<K>, area: u32, word: usize) -> &mut [u64; 4] {
        let area = &mut *self.areas[area as usize];
        if area.loaded >> word & 1 == 0 {
            area.loaded |= 1 << word;
            let layer = engine.storage.layer_at(area.slot);
            if let Some(filled) = layer.filled_value() {
                area.levels[word] = std::array::from_fn(|plane| if filled >> plane & 1 != 0 { u64::MAX } else { 0 });
                return &mut area.levels[word];
            }
            area.levels[word] = [0; 4];
            for row in 0..ROWS_IN_WORD {
                let nibbles = layer.row(word * ROWS_IN_WORD + row);
                for (plane, bits) in area.levels[word].iter_mut().enumerate() {
                    *bits |= gather(nibbles >> plane) << (16 * row);
                }
            }
        }
        &mut area.levels[word]
    }

    fn raise<K>(&mut self, engine: &LightEngine<K>, area: u32, index: usize, level: u8) {
        self.word(engine, area, index >> 6);
        self.areas[area as usize].write(index >> 6, 1 << (index & 63), level);
    }

    fn relax<K: LayerKind, G: LightChunkGetter>(
        &mut self,
        engine: &mut LightEngine<K>,
        (chunks, known): (&mut ChunkCache<G>, &mut KnownPassages),
        from: &Relaxed,
    ) {
        let direction = from.direction;
        let (to_area, to_index) = match index_neighbor(from.index, direction) {
            Some(index) => (from.area, index),
            None => match self.beside(engine, (chunks, known), from.area, direction) {
                MISSING => return,
                other => (other, wrapped(from.index, direction)),
            },
        };
        let (word, bit) = (to_index >> 6, 1u64 << (to_index & 63));
        let passages = &self.areas[to_area as usize].passages;
        let open = passages.open[word] & bit != 0;
        if !open && passages.partial[word] & bit == 0 {
            return;
        }
        let to_level = self.level(engine, to_area, to_index);
        if from.level <= to_level + 1 {
            return;
        }
        let new_level = if open && self.areas[from.area as usize].passages.open[from.index >> 6] >> (from.index & 63) & 1 != 0 {
            from.level - 1
        } else {
            let from_node = cell(self.areas[from.area as usize].node, from.index);
            let to_state = chunks.state(from_node.step(direction)).light();
            let new_level = i32::from(from.level) - i32::from(opacity(to_state));
            if new_level <= i32::from(to_level) || shape_occludes(chunks.state(from_node).light(), to_state, direction) {
                return;
            }
            new_level as u8
        };
        self.raise(engine, to_area, to_index, new_level);
        if new_level > 1 {
            self.later[usize::from(new_level)].push((to_area, to_index as u16));
        }
    }

    fn spread<K: LayerKind, G: LightChunkGetter>(
        &mut self,
        engine: &mut LightEngine<K>,
        (chunks, known): (&mut ChunkCache<G>, &mut KnownPassages),
        place: u32,
        level: u8,
    ) {
        for word in set_bits(self.areas[place as usize].current.filled) {
            let area = &mut *self.areas[place as usize];
            let cells = area.current.words[word];
            let open = cells & area.passages.open[word];
            let mut partial = cells & !open;
            if open != 0 {
                if area.targets.filled == 0 {
                    self.targeted.push(place);
                }
                area.targets.add(word, (open & !WEST_EDGE) >> 1 | (open & !EAST_EDGE) << 1 | open >> 16 | open << 16);
                let (first_row, last_row) = (word & 3 == 0, word & 3 == 3);
                if !first_row {
                    area.targets.add(word - 1, open << 48);
                }
                if !last_row {
                    area.targets.add(word + 1, open >> 48);
                }
                if word >= 4 {
                    area.targets.add(word - 4, open);
                }
                if word < CELL_WORDS - 4 {
                    area.targets.add(word + 4, open);
                }
                let crossing = [
                    (Direction::West, (open & WEST_EDGE) << 15, word),
                    (Direction::East, (open & EAST_EDGE) >> 15, word),
                    (Direction::North, if first_row { open << 48 } else { 0 }, word | 3),
                    (Direction::South, if last_row { open >> 48 } else { 0 }, word & !3),
                    (Direction::Down, if word < 4 { open } else { 0 }, word + 60),
                    (Direction::Up, if word >= CELL_WORDS - 4 { open } else { 0 }, word.wrapping_sub(60)),
                ];
                for (direction, crossed, to_word) in crossing {
                    if crossed == 0 {
                        continue;
                    }
                    let other = self.beside(engine, (chunks, known), place, direction);
                    if other == MISSING {
                        continue;
                    }
                    let area = &mut *self.areas[other as usize];
                    if area.targets.filled == 0 {
                        self.targeted.push(other);
                    }
                    area.targets.add(to_word, crossed);
                }
            }
            while partial != 0 {
                let index = word << 6 | partial.trailing_zeros() as usize;
                partial &= partial - 1;
                for direction in Direction::ALL {
                    self.relax(engine, (chunks, known), &Relaxed { area: place, index, direction, level });
                }
            }
        }
    }

    fn settle<K: LayerKind, G: LightChunkGetter>(
        &mut self,
        engine: &mut LightEngine<K>,
        (chunks, known): (&mut ChunkCache<G>, &mut KnownPassages),
        place: u32,
        level: u8,
    ) {
        for word in set_bits(std::mem::take(&mut self.areas[place as usize].targets.filled)) {
            let area = &mut *self.areas[place as usize];
            let targets = std::mem::take(&mut area.targets.words[word]);
            let reached = targets & (area.passages.open[word] | area.passages.partial[word]);
            if reached == 0 {
                continue;
            }
            let levels = self.word(engine, place, word);
            let darker = reached & !at_least(levels, level);
            if darker == 0 {
                continue;
            }
            let open = darker & self.areas[place as usize].passages.open[word];
            if open != 0 {
                let area = &mut *self.areas[place as usize];
                area.write(word, open, level);
                if level > 1 {
                    if area.next.filled == 0 {
                        self.next.push(place);
                    }
                    area.next.add(word, open);
                }
            }
            let mut partial = darker & !open;
            while partial != 0 {
                let index = word << 6 | partial.trailing_zeros() as usize;
                partial &= partial - 1;
                for direction in Direction::ALL {
                    let (from_area, from_index) = match index_neighbor(index, direction.opposite()) {
                        Some(from) => (place, from),
                        None => match self.beside(engine, (chunks, known), place, direction.opposite()) {
                            MISSING => continue,
                            other => (other, wrapped(index, direction.opposite())),
                        },
                    };
                    let from = &self.areas[from_area as usize];
                    if (from.current.words[from_index >> 6] & from.passages.open[from_index >> 6]) >> (from_index & 63) & 1 != 0 {
                        self.relax(engine, (chunks, known), &Relaxed { area: from_area, index: from_index, direction, level: level + 1 });
                    }
                }
            }
        }
    }

    fn store<K>(&mut self, engine: &mut LightEngine<K>) {
        for area in &self.areas[..self.used] {
            if area.changed == 0 {
                continue;
            }
            let layer = engine.storage.layer_at_mut(area.slot);
            let mut affected = 0;
            for word in set_bits(area.changed) {
                let raised = area.raised[word];
                for row in (0..ROWS_IN_WORD).filter(|row| raised >> (16 * row) & 0xFFFF != 0) {
                    let mut nibbles = 0;
                    for (plane, bits) in area.levels[word].iter().enumerate() {
                        nibbles |= scatter(bits >> (16 * row) & 0xFFFF) << plane;
                    }
                    layer.set_row(word * ROWS_IN_WORD + row, nibbles);
                }
                affected |= rows_mask(word, raised);
            }
            engine.storage.mark_affected(area.slot, affected);
        }
        self.areas.truncate(KEPT_AREAS);
        self.used = 0;
        self.index.clear();
    }
}

impl<K: LayerKind> LightEngine<K> {
    pub(crate) fn flood_increases<G: LightChunkGetter>(&mut self, chunks: &mut ChunkCache<G>, known: &mut KnownPassages) {
        if self.increases.is_empty() {
            return;
        }
        let mut flood = std::mem::take(&mut self.flood);
        while let Some((node, entry)) = self.increases.pop() {
            let node = Node::unpack(node);
            let area = flood.enter(self, (chunks, known), node.section());
            assert!(area != MISSING, "light is only read in sections that store it");
            let index = node.index();
            let target = from_level(entry);
            let mut level = flood.level(self, area, index);
            if is_increase_from_emission(entry) && level < target {
                flood.raise(self, area, index, target);
                level = target;
            }
            if level != target {
                continue;
            }
            for direction in Direction::ALL {
                if propagates(entry, direction) {
                    flood.relax(self, (chunks, known), &Relaxed { area, index, direction, level });
                }
            }
        }
        for level in (2..LEVELS as u8).rev() {
            let mut later = std::mem::take(&mut flood.later[usize::from(level)]);
            for (area, index) in later.drain(..) {
                let index = usize::from(index);
                if flood.level(self, area, index) != level {
                    continue;
                }
                let entered = &mut *flood.areas[area as usize];
                if entered.next.filled == 0 {
                    flood.next.push(area);
                }
                entered.next.add(index >> 6, 1 << (index & 63));
            }
            flood.later[usize::from(level)] = later;
            let finished = std::mem::take(&mut flood.active);
            flood.active = std::mem::replace(&mut flood.next, finished);
            flood.next.clear();
            let active = std::mem::take(&mut flood.active);
            for &area in &active {
                let area = &mut *flood.areas[area as usize];
                std::mem::swap(&mut area.current, &mut area.next);
            }
            for &area in &active {
                flood.spread(self, (chunks, known), area, level);
            }
            let mut targeted = std::mem::take(&mut flood.targeted);
            for area in targeted.drain(..) {
                flood.settle(self, (chunks, known), area, level - 1);
            }
            flood.targeted = targeted;
            for &area in &active {
                flood.areas[area as usize].current.clear();
            }
            flood.active = active;
        }
        flood.active.clear();
        flood.store(self);
        self.flood = flood;
    }
}

fn cell(section: i64, index: usize) -> Node {
    let index = index as i32;
    Node { x: section_x(section) << 4 | index & 15, y: section_y(section) << 4 | index >> 8, z: section_z(section) << 4 | index >> 4 & 15 }
}

fn wrapped(index: usize, direction: Direction) -> usize {
    match direction {
        Direction::Down => index | 15 << 8,
        Direction::Up => index & 255,
        Direction::North => index | 15 << 4,
        Direction::South => index & !(15 << 4),
        Direction::West => index | 15,
        Direction::East => index & !15,
    }
}
