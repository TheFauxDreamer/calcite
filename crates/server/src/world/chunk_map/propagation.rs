use super::ChunkPos;
use super::grid::Grid;
use super::touches::Touches;
use crate::world::pos_hash::PosMap;

const UNCHANGED: u8 = u8::MAX;

pub struct LevelChange {
    pub pos: ChunkPos,
    pub old: u8,
    pub new: u8,
}

pub struct LevelGraph {
    absent: u8,
    touch_level: u8,
    touches: Touches,
    sources: PosMap<ChunkPos, u8>,
    levels: Grid,
    before: Grid,
    moved: Vec<ChunkPos>,
    changed: PosMap<ChunkPos, u8>,
}

type Buckets = Vec<Vec<ChunkPos>>;

impl LevelGraph {
    pub fn new(absent: u8, touch_level: u8, touch_timeout: i64) -> LevelGraph {
        LevelGraph {
            absent,
            touch_level,
            touches: Touches::new(touch_timeout),
            sources: Default::default(),
            levels: Grid::new(absent),
            before: Grid::new(UNCHANGED),
            moved: Vec::new(),
            changed: Default::default(),
        }
    }

    pub fn level(&self, pos: ChunkPos) -> u8 {
        self.levels.get(pos)
    }

    fn own_source(&self, pos: ChunkPos) -> u8 {
        self.sources.get(&pos).copied().unwrap_or(self.absent)
    }

    fn source(&self, pos: ChunkPos) -> u8 {
        let own = self.own_source(pos);
        if own > self.touch_level && self.touches.holds(pos) { self.touch_level } else { own }
    }

    pub fn set_source(&mut self, pos: ChunkPos, level: u8) {
        let level = level.min(self.absent);
        if self.own_source(pos) == level {
            return;
        }
        let old = self.source(pos);
        if level < self.absent {
            self.sources.insert(pos, level);
        } else {
            self.sources.remove(&pos);
        }
        self.source_changed(pos, old);
    }

    pub fn touch(&mut self, pos: ChunkPos) {
        if self.touches.touch(pos) && self.own_source(pos) > self.touch_level {
            self.source_changed(pos, self.own_source(pos));
        }
    }

    pub fn purge_touches(&mut self) {
        for pos in self.touches.purge() {
            if self.own_source(pos) > self.touch_level {
                self.source_changed(pos, self.touch_level);
            }
        }
    }

    fn source_changed(&mut self, pos: ChunkPos, old: u8) {
        let (new, held) = (self.source(pos), self.level(pos));
        let moot = if new > old { held < old } else { held <= new };
        if !moot {
            self.changed.entry(pos).or_insert(old);
        }
    }

    pub fn update(&mut self, out: &mut Vec<LevelChange>) {
        if self.changed.is_empty() {
            return;
        }
        let changed = std::mem::take(&mut self.changed);
        let mut lowered = self.buckets();
        self.raise(&changed, &mut lowered);
        for &pos in changed.keys() {
            let (source, held) = (self.source(pos), self.level(pos));
            if source < held {
                self.lower(pos, source, &mut lowered);
            }
        }
        for level in 0..self.absent - 1 {
            for pos in std::mem::take(&mut lowered[usize::from(level)]) {
                if self.level(pos) != level {
                    continue;
                }
                for neighbour in neighbours(pos) {
                    if level + 1 < self.level(neighbour) {
                        self.lower(neighbour, level + 1, &mut lowered);
                    }
                }
            }
        }
        let mut moved = std::mem::take(&mut self.moved);
        moved.sort_unstable();
        out.extend(moved.into_iter().map(|pos| LevelChange { pos, old: self.before.put(pos, UNCHANGED), new: self.level(pos) }).filter(|change| change.old != change.new));
    }

    fn set_level(&mut self, pos: ChunkPos, level: u8) {
        let old = self.levels.put(pos, level);
        if self.before.get(pos) == UNCHANGED {
            self.before.put(pos, old);
            self.moved.push(pos);
        }
    }

    fn buckets(&self) -> Buckets {
        vec![Vec::new(); usize::from(self.absent)]
    }

    fn lower(&mut self, pos: ChunkPos, level: u8, lowered: &mut Buckets) {
        self.set_level(pos, level);
        lowered[usize::from(level)].push(pos);
    }

    fn raise(&mut self, changed: &PosMap<ChunkPos, u8>, lowered: &mut Buckets) {
        let mut cleared = self.buckets();
        for (&pos, &old) in changed {
            if old < self.absent && self.level(pos) == old && self.source(pos) > old {
                self.set_level(pos, self.absent);
                cleared[usize::from(old)].push(pos);
            }
        }
        for level in 0..self.absent - 1 {
            let next = usize::from(level) + 1;
            let (done, rest) = cleared.split_at_mut(next);
            for &pos in &done[usize::from(level)] {
                for neighbour in neighbours(pos) {
                    if self.level(neighbour) == level + 1 {
                        self.set_level(neighbour, self.absent);
                        rest[0].push(neighbour);
                    }
                }
            }
        }
        for pos in cleared.into_iter().flatten() {
            let around = neighbours(pos).map(|neighbour| self.level(neighbour).saturating_add(1)).min().unwrap_or(self.absent);
            let level = around.min(self.source(pos));
            if level < self.level(pos) {
                self.lower(pos, level, lowered);
            }
        }
    }
}

fn neighbours((x, z): ChunkPos) -> impl Iterator<Item = ChunkPos> {
    (-1..=1).flat_map(move |dx| (-1..=1).map(move |dz| (x + dx, z + dz))).filter(move |&pos| pos != (x, z))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use calcite_random::{LegacyRandom, RandomSource};

    use super::{ChunkPos, LevelGraph};

    const ABSENT: u8 = 9;
    const TOUCH: u8 = 6;
    const SPREAD: i32 = 12;

    fn expected(sources: &BTreeMap<ChunkPos, u8>, (x, z): ChunkPos) -> u8 {
        sources.iter().map(|(&(sx, sz), &level)| i32::from(level) + (sx - x).abs().max((sz - z).abs())).min().map_or(ABSENT, |level| level.min(i32::from(ABSENT)) as u8)
    }

    #[test]
    fn levels_are_the_nearest_sources() {
        let mut random = LegacyRandom::new(3);
        let mut graph = LevelGraph::new(ABSENT, TOUCH, 1);
        let mut own: BTreeMap<ChunkPos, u8> = BTreeMap::new();
        let mut touched: BTreeMap<ChunkPos, i64> = BTreeMap::new();
        let mut held: BTreeMap<ChunkPos, u8> = BTreeMap::new();
        for _ in 0..3000 {
            for _ in 0..random.next_int_bounded(8) {
                let pos = (random.next_int_bounded(SPREAD), random.next_int_bounded(SPREAD));
                match random.next_int_bounded(5) {
                    0 | 1 => {
                        let level = random.next_int_bounded(i32::from(ABSENT)) as u8;
                        own.insert(pos, level);
                        graph.set_source(pos, level);
                    }
                    2 | 3 => {
                        let pos = own.keys().next().copied().unwrap_or(pos);
                        own.remove(&pos);
                        graph.set_source(pos, ABSENT);
                    }
                    _ => {
                        touched.insert(pos, 1);
                        graph.touch(pos);
                    }
                }
            }
            if random.next_int_bounded(3) == 0 {
                graph.purge_touches();
                touched.values_mut().for_each(|left| *left -= 1);
                touched.retain(|_, left| *left >= 0);
            }
            let mut changes = Vec::new();
            graph.update(&mut changes);
            assert!(changes.windows(2).all(|pair| pair[0].pos < pair[1].pos));
            let mut sources = own.clone();
            touched.keys().for_each(|&pos| {
                let source = sources.entry(pos).or_insert(TOUCH);
                *source = (*source).min(TOUCH);
            });
            for change in &changes {
                assert_eq!(held.get(&change.pos).copied().unwrap_or(ABSENT), change.old);
                assert_ne!(change.old, change.new);
                held.insert(change.pos, change.new);
            }
            for x in -10..SPREAD + 10 {
                for z in -10..SPREAD + 10 {
                    let level = expected(&sources, (x, z));
                    assert_eq!(graph.level((x, z)), level);
                    assert_eq!(held.get(&(x, z)).copied().unwrap_or(ABSENT), level);
                }
            }
        }
    }
}
