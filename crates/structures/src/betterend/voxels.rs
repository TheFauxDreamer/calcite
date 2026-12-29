//! A shape made when its structure starts, block by block (BCLib's `StructureWorld`, `VoxelPiece`).

use std::collections::HashMap;

use calcite_data::BlockState;
use calcite_java::{GrowingHashSet, JavaHash};
use calcite_nbt::{Compound, Tag};
use calcite_worldgen::feature::java_set::PosMap;
use calcite_worldgen::template::read_state;

use crate::geometry::BoundingBox;
use crate::save::{Problem, Writer, position};

const PACKED_HEIGHTS: std::ops::RangeInclusive<i32> = -2048..=2047;
const PACKED_STATES: usize = 4096;

/// A `ChunkPos` in a `HashMap`.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key([i32; 2]);

impl JavaHash for Key {
    fn java_hash(&self) -> i32 {
        crate::aether::chunk_hash(self.0)
    }
}

#[derive(Default)]
struct Part {
    /// Positions within the chunk.
    blocks: PosMap<BlockState>,
}

pub struct Voxels {
    parts: HashMap<Key, Part>,
    /// The chunks in the order they came up.
    order: Vec<Key>,
    last: Option<Key>,
    min: [i32; 3],
    max: [i32; 3],
}

impl Default for Voxels {
    fn default() -> Voxels {
        Voxels { parts: HashMap::new(), order: Vec::new(), last: None, min: [i32::MAX; 3], max: [i32::MIN; 3] }
    }
}

impl Voxels {
    /// The highest and lowest block are only looked for among those that are not in the same chunk as the one before.
    pub fn set(&mut self, position: [i32; 3], state: BlockState) {
        let [x, y, z] = position;
        let key = Key([x >> 4, z >> 4]);
        if self.last != Some(key) {
            self.last = Some(key);
            for (axis, at) in [(0, key.0[0]), (1, y), (2, key.0[1])] {
                self.min[axis] = self.min[axis].min(at);
                self.max[axis] = self.max[axis].max(at);
            }
        }
        self.part(key).blocks.put([x & 15, y, z & 15], state);
    }

    fn part(&mut self, key: Key) -> &mut Part {
        let Voxels { parts, order, .. } = self;
        parts.entry(key).or_insert_with(|| {
            order.push(key);
            Part::default()
        })
    }

    /// The blocks in a chunk, positioned within it; none if the shape has no part of it.
    pub fn in_chunk(&self, chunk: [i32; 2]) -> Option<impl Iterator<Item = ([i32; 3], BlockState)> + '_> {
        self.parts.get(&Key(chunk)).map(|part| part.blocks.iter())
    }

    pub fn bounding_box(&self) -> BoundingBox {
        let ([min_x, min_y, min_z], [max_x, max_y, max_z]) = (self.min, self.max);
        if min_x == i32::MAX || max_x == i32::MIN || min_z == i32::MAX || max_z == i32::MIN {
            return BoundingBox::infinite();
        }
        BoundingBox::new(min_x << 4, min_y, min_z << 4, max_x << 4 | 15, max_y, max_z << 4 | 15)
    }

    pub fn save(&self, tag: &mut Writer) {
        let mut world = Writer::default();
        for (axis, name) in ["X", "Y", "Z"].into_iter().enumerate() {
            world.int(&format!("min{name}"), self.min[axis]);
            world.int(&format!("max{name}"), self.max[axis]);
        }
        let mut order = GrowingHashSet::default();
        for &key in &self.order {
            order.insert(key);
        }
        let parts = order.into_ordered().into_iter().map(|key| Tag::Compound(self.parts[&key].save(key.0))).collect();
        world.put("parts", Tag::List(parts));
        tag.put("world", Tag::Compound(world.0));
    }

    pub fn load(tag: &Compound, problems: &mut Vec<Problem>) -> Voxels {
        let mut voxels = Voxels::default();
        let Some(world) = tag.compound("world") else {
            return voxels;
        };
        for (axis, name) in ["X", "Y", "Z"].into_iter().enumerate() {
            voxels.min[axis] = world.int(&format!("min{name}")).unwrap_or(i32::MAX);
            voxels.max[axis] = world.int(&format!("max{name}")).unwrap_or(i32::MIN);
        }
        for saved in world.list("parts").unwrap_or_default() {
            let Tag::Compound(saved) = saved else {
                continue;
            };
            let key = Key([saved.int("x").unwrap_or(0), saved.int("z").unwrap_or(0)]);
            let part = Part::load(saved, problems);
            *voxels.part(key) = part;
        }
        voxels
    }
}

impl Part {
    fn save(&self, [x, z]: [i32; 2]) -> Compound {
        let mut numbers: HashMap<BlockState, i32> = HashMap::new();
        let mut states = Vec::new();
        for (_, state) in self.blocks.iter() {
            numbers.entry(state).or_insert_with(|| {
                states.push(Tag::Compound(state_tag(state)));
                states.len() as i32 - 1
            });
        }
        let packs = numbers.len() <= PACKED_STATES && self.blocks.iter().all(|([_, y, _], _)| PACKED_HEIGHTS.contains(&y));
        let mut tag = Writer::default();
        tag.int("x", x);
        tag.int("z", z);
        tag.put("states", Tag::List(states));
        if packs {
            let pack = |([x, y, z], state): ([i32; 3], BlockState)| x << 28 | z << 24 | (y & 4095) << 12 | numbers[&state];
            tag.put("packed", Tag::IntArray(self.blocks.iter().map(pack).collect()));
        } else {
            let single = |(position, state): ([i32; 3], BlockState)| {
                let mut block = Writer::default();
                block.put("pos", Tag::IntArray(position.to_vec()));
                block.int("state", numbers[&state]);
                Tag::Compound(block.0)
            };
            tag.put("blocks", Tag::List(self.blocks.iter().map(single).collect()));
        }
        tag.0
    }

    fn load(tag: &Compound, problems: &mut Vec<Problem>) -> Part {
        let states = load_states(tag.list("states").unwrap_or_default(), problems);
        let mut part = Part::default();
        if let Some(Tag::IntArray(packed)) = tag.get("packed") {
            for &value in packed {
                if let Some(&state) = states.get((value & 4095) as usize) {
                    part.blocks.put([(value >> 28) & 15, value << 8 >> 20, (value >> 24) & 15], state);
                }
            }
            return part;
        }
        for block in tag.list("blocks").unwrap_or_default() {
            let Tag::Compound(block) = block else {
                continue;
            };
            let (Some(position), Some(number)) = (block.get("pos").and_then(position), block.int("state")) else {
                continue;
            };
            let state = states.get(number as usize).copied().or_else(|| BlockState::from_id(u16::try_from(number).ok()?));
            part.blocks.put(position, state.unwrap_or(BlockState::AIR));
        }
        part
    }
}

/// `NbtUtils.writeBlockState`.
pub fn state_tag(state: BlockState) -> Compound {
    let mut tag = Writer::default();
    let block = state.block();
    tag.string("id", block.name());
    let mut properties = Writer::default();
    for property in block.properties() {
        let value = state.value(property).expect("a block's states have all its properties");
        properties.string(property.name(), property.values()[value]);
    }
    if !properties.0.is_empty() {
        tag.put("properties", Tag::Compound(properties.0));
    }
    tag.0
}

/// BCLib's `NbtHelper.readBlockState` of each entry, which still knows how states were written before.
pub fn load_states(states: &[Tag], problems: &mut Vec<Problem>) -> Vec<BlockState> {
    let mut warnings = Vec::new();
    let mut read = |tag: &Tag| {
        let Tag::Compound(tag) = tag else {
            return BlockState::AIR;
        };
        let (None, Some(name)) = (tag.get("id"), tag.get("Name")) else {
            return read_state(tag, &mut warnings);
        };
        let mut modern = Writer::default();
        modern.put("id", name.clone());
        if let Some(properties) = tag.compound("Properties") {
            modern.put("properties", Tag::Compound(properties.clone()));
        }
        read_state(&modern.0, &mut warnings)
    };
    let states = states.iter().map(&mut read).collect();
    problems.extend(warnings.into_iter().map(Problem::Warning));
    states
}
