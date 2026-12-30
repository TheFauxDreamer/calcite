#[allow(dead_code)]
mod support;

use std::sync::OnceLock;

use calcite_data::{Block, BlockState};
use calcite_lighting::{DataLayer, LightLayer};
use support::world::{TestChunk, World};

const MIN_Y: i32 = -32;
const HEIGHT: i32 = 128;
const RADIUS: i32 = 2;
const EDITS: usize = 60;
const ROUNDS: usize = 12;
const KINDS: [&str; 14] = [
    "minecraft:air",
    "minecraft:stone",
    "minecraft:water",
    "minecraft:oak_leaves",
    "minecraft:glass",
    "minecraft:smooth_stone_slab",
    "minecraft:oak_stairs",
    "minecraft:snow",
    "minecraft:dirt_path",
    "minecraft:tinted_glass",
    "minecraft:glowstone",
    "minecraft:torch",
    "minecraft:lava",
    "minecraft:sculk_sensor",
];

struct Random(u64);

impl Random {
    fn below(&mut self, bound: i32) -> i32 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) % bound as u64) as i32
    }

    fn state(&mut self) -> BlockState {
        let states = &states()[self.below(KINDS.len() as i32) as usize];
        states[self.below(states.len() as i32) as usize]
    }
}

fn states() -> &'static [Vec<BlockState>] {
    static STATES: OnceLock<Vec<Vec<BlockState>>> = OnceLock::new();
    STATES.get_or_init(|| {
        let of = |kind: &str| {
            let block = Block::from_name(kind).expect("the block exists");
            (0..BlockState::count() as u16).filter_map(BlockState::from_id).filter(|state| state.block() == block).collect()
        };
        KINDS.into_iter().map(of).collect()
    })
}

fn stone() -> BlockState {
    Block::from_name("minecraft:stone").expect("stone is a block").default_state()
}

fn random_chunk(random: &mut Random, islands: bool) -> TestChunk {
    let mut chunk = TestChunk::new(MIN_Y, HEIGHT);
    let slope = [random.below(3) - 1, random.below(3) - 1];
    let base = random.below(40) + 20;
    let height = |x: i32, z: i32| (base + slope[0] * x + slope[1] * z).clamp(17, HEIGHT - 20);
    for section in 0..HEIGHT >> 4 {
        let scattered: Vec<(i32, BlockState)> = (0..random.below(160)).map(|_| (random.below(4096), random.state())).collect();
        let tunnel = [random.below(16), random.below(16), random.below(5) + 1];
        let floating = islands && section == 6 && random.below(2) == 0;
        chunk.copy_section(section as usize, |x, y, z| {
            let above_bottom = section * 16 + y;
            let solid = if islands { floating && y > 4 } else { above_bottom < height(x, z) };
            if !solid {
                return BlockState::AIR;
            }
            if let Some(&(_, state)) = scattered.iter().find(|(at, _)| *at == y << 8 | z << 4 | x) {
                return state;
            }
            let hollow = (x - tunnel[0]).abs() < tunnel[2] || (y - tunnel[1]).abs() < tunnel[2] / 2;
            if hollow && above_bottom > 0 { BlockState::AIR } else { stone() }
        });
    }
    chunk.initialize_light_sources();
    chunk
}

fn layers(world: &World) -> Vec<Option<[u8; 2048]>> {
    let mut found = Vec::new();
    for layer in [LightLayer::Block, LightLayer::Sky] {
        for x in -RADIUS - 1..=RADIUS + 1 {
            for z in -RADIUS - 1..=RADIUS + 1 {
                for y in world.engine.min_light_section()..=world.engine.max_light_section() {
                    found.push(world.engine.data_layer(layer, x, y, z).map(DataLayer::to_bytes));
                }
            }
        }
    }
    found
}

fn update(ordered: &mut World, flooded: &mut World) {
    ordered.engine.run_light_updates(&ordered.chunks);
    flooded.engine.settle_light(&flooded.chunks);
    for layer in [LightLayer::Block, LightLayer::Sky] {
        assert_eq!(ordered.engine.take_light_updates(layer), flooded.engine.take_light_updates(layer));
    }
    assert!(layers(ordered) == layers(flooded), "the flooded light differs from the ordered light");
}

fn compare(seed: u64, islands: bool, sky: bool) {
    let mut worlds = [World::new(MIN_Y, HEIGHT, sky), World::new(MIN_Y, HEIGHT, sky)];
    let mut random = Random(seed);
    let mut positions: Vec<(i32, i32)> = (-RADIUS..=RADIUS).flat_map(|x| (-RADIUS..=RADIUS).map(move |z| (x, z))).collect();
    for index in (1..positions.len()).rev() {
        positions.swap(index, random.below(index as i32 + 1) as usize);
    }
    for &(x, z) in &positions {
        let before = random.0;
        for world in &mut worlds {
            random.0 = before;
            world.put(x, z, random_chunk(&mut random, islands));
            world.engine.initialize_light_sections(x, z, &&world.chunks.loaded[&(x, z)].blocks);
            world.engine.finish_initialize_light(&world.chunks, x, z, false);
        }
        let [ordered, flooded] = &mut worlds;
        update(ordered, flooded);
    }
    for &(x, z) in &positions {
        for world in &mut worlds {
            world.engine.light_chunk(&world.chunks, x, z, false);
            world.chunk_mut(x, z).lit = true;
        }
        let [ordered, flooded] = &mut worlds;
        update(ordered, flooded);
    }
    for round in 0..ROUNDS {
        for _ in 0..EDITS {
            let side = (RADIUS * 2 + 1) * 16;
            let (x, y, z) = (random.below(side) - RADIUS * 16, random.below(HEIGHT) + MIN_Y, random.below(side) - RADIUS * 16);
            let state = if random.below(2) == 0 { BlockState::AIR } else { random.state() };
            for world in &mut worlds {
                world.set(x, y, z, state);
            }
        }
        let [ordered, flooded] = &mut worlds;
        update(ordered, flooded);
        if round % 4 == 3 {
            let (x, z) = positions[random.below(positions.len() as i32) as usize];
            for world in &mut worlds {
                world.unload(x, z);
            }
            let [ordered, flooded] = &mut worlds;
            update(ordered, flooded);
            for world in &mut worlds {
                world.load(x, z);
                world.engine.initialize_light_sections(x, z, &&world.chunks.loaded[&(x, z)].blocks);
                world.engine.finish_initialize_light(&world.chunks, x, z, true);
            }
            let [ordered, flooded] = &mut worlds;
            update(ordered, flooded);
        }
    }
}

#[test]
fn flooded_light_matches_the_ordered_light() {
    for seed in 0..12 {
        compare(seed, false, true);
    }
    for seed in 12..18 {
        compare(seed, true, true);
        compare(seed, false, false);
    }
}
