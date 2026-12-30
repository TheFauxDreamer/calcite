use std::cell::RefCell;

use calcite_data::{Block, BlockState};
use calcite_physics::{Aabb, BlockCollisions, BlockGetter, CollisionContext, CollisionGetter, SectionShapes, visit_block_collisions};

const REMEMBERED: usize = 4;
const AREAS: u64 = 60_000;

type Peek = ((i32, i32), bool);

struct Terrain {
    seed: u64,
    fence: BlockState,
    water: BlockState,
    plain: [BlockState; 5],
    peeks: RefCell<Vec<Peek>>,
}

fn mix(seed: u64, parts: [i32; 3]) -> u64 {
    parts.iter().fold(seed, |hash, &part| {
        let hash = (hash ^ part as u32 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        hash ^ hash >> 29
    })
}

fn state(name: &str) -> BlockState {
    Block::from_name(name).unwrap_or_else(|| panic!("unknown block {name}")).default_state()
}

impl Terrain {
    fn new() -> Terrain {
        Terrain {
            seed: 1,
            fence: state("minecraft:oak_fence"),
            water: state("minecraft:water"),
            plain: ["minecraft:air", "minecraft:stone", "minecraft:oak_slab", "minecraft:short_grass", "minecraft:snow"].map(state),
            peeks: RefCell::default(),
        }
    }

    fn section(&self, [x, y, z]: [i32; 3]) -> u64 {
        mix(self.seed, [x >> 4, y >> 4, z >> 4]) % 8
    }

    fn state_at(&self, pos: [i32; 3]) -> BlockState {
        let draw = mix(self.seed ^ 0x5555, pos) >> 8;
        match self.section(pos) {
            0 | 1 => BlockState::AIR,
            6 if draw % 16 == 0 => self.fence,
            7 if draw % 16 == 0 => self.water,
            _ => self.plain[(draw >> 8) as usize % self.plain.len()],
        }
    }

    fn loaded(&self, x: i32, z: i32) -> bool {
        mix(self.seed ^ 0x3333, [x, 0, z]) >> 5 & 7 != 0
    }
}

#[derive(Clone, Copy)]
struct Column<'a> {
    terrain: &'a Terrain,
    x: i32,
    z: i32,
}

impl Column<'_> {
    fn section(&self, y: i32) -> u64 {
        self.terrain.section([self.x << 4, y, self.z << 4])
    }
}

impl BlockGetter for Column<'_> {
    fn block_state(&self, pos: [i32; 3]) -> BlockState {
        assert_eq!([pos[0] >> 4, pos[2] >> 4], [self.x, self.z]);
        self.terrain.state_at(pos)
    }

    fn section_shapes(&self, y: i32) -> SectionShapes {
        match self.section(y) {
            0 | 1 => SectionShapes::Air,
            6 => SectionShapes::Any,
            _ => SectionShapes::Plain,
        }
    }

    fn section_has_fluids(&self, y: i32) -> bool {
        self.section(y) == 7
    }
}

#[derive(Clone, Copy)]
struct View<'a>(&'a Terrain);

impl BlockGetter for View<'_> {
    fn block_state(&self, pos: [i32; 3]) -> BlockState {
        self.0.state_at(pos)
    }
}

impl<'a> CollisionGetter for View<'a> {
    type Chunk = Column<'a>;

    fn chunk_for_collisions(&self, x: i32, z: i32) -> Option<Column<'a>> {
        let chunk = self.unnoted_chunk(x, z).flatten();
        self.note_chunk(x, z, chunk.is_some());
        chunk
    }

    fn unnoted_chunk(&self, x: i32, z: i32) -> Option<Option<Column<'a>>> {
        Some(self.0.loaded(x, z).then_some(Column { terrain: self.0, x, z }))
    }

    fn note_chunk(&self, x: i32, z: i32, present: bool) {
        self.0.peeks.borrow_mut().push(((x, z), present));
    }
}

fn remembered(start: &[Peek], peeks: &[Peek]) -> Vec<Peek> {
    let mut recent = start.to_vec();
    for &(pos, present) in peeks {
        if !recent.iter().any(|&(known, _)| known == pos) {
            recent.insert(0, (pos, present));
            recent.truncate(REMEMBERED);
        }
    }
    recent
}

#[test]
fn a_plain_region_finds_and_reads_what_the_cursor_does() {
    let mut terrain = Terrain::new();
    let context = CollisionContext::empty();
    let mut found = 0;
    for round in 0..AREAS {
        terrain.seed = round / 50;
        let draw = |salt: i32, bound: u64| (mix(round, [salt, 0, 0]) >> 11) % bound;
        let min = [draw(0, 512), draw(1, 1024), draw(2, 512)].map(|value| value as f64 / 16.0 - 16.0);
        let size = [draw(3, 48), draw(4, 48), draw(5, 48)].map(|value| value as f64 / 16.0);
        let area = Aabb { min, max: std::array::from_fn(|axis| min[axis] + size[axis]) };

        let slow: Vec<_> = BlockCollisions::new(View(&terrain), &context, area).map(|(pos, shape)| (pos, shape.boxes().collect::<Vec<Aabb>>())).collect();
        let slow_peeks = terrain.peeks.take();
        let mut fast = Vec::new();
        visit_block_collisions(View(&terrain), &context, area, |pos, shape| fast.push((pos, shape.boxes().collect::<Vec<Aabb>>())));
        let fast_peeks = terrain.peeks.take();

        assert_eq!(slow, fast, "{area:?}");
        found += slow.len();
        let nearby = slow_peeks.first().map_or((0, 0), |&(pos, _)| pos);
        let known: Vec<Peek> = (0..draw(6, 1 + REMEMBERED as u64) as i32)
            .map(|index| ((nearby.0 + index % 2, nearby.1 + index / 2 - 1), true))
            .collect();
        assert_eq!(remembered(&known, &slow_peeks), remembered(&known, &fast_peeks), "{area:?}");
    }
    assert!(found > 100_000, "{found}");
}
