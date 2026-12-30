use calcite_data::BlockState;
use calcite_random::{LegacyRandom, RandomSource};
use calcite_world::GameRules;

use super::plans::TickPlans;
use super::{ChunkTickRules, PRECIPITATION_CHANCE, SectionWalk};
use crate::world::Level;
use crate::world::blocks::{Pos, UPDATE_ALL};
use crate::world::shell::{RADIUS, Shell, state};

const FLOOR: i32 = -60;
const STEPS: usize = 6000;

#[derive(Clone, Copy)]
struct Scene {
    name: &'static str,
    biome: &'static str,
    ground: &'static [&'static str],
    changes: usize,
    relief: i32,
}

const SCENES: [Scene; 7] = [
    Scene { name: "meadow", biome: "minecraft:plains", ground: &["bedrock", "dirt", "dirt", "grass_block"], changes: 150, relief: 0 },
    Scene { name: "busy meadow", biome: "minecraft:snowy_plains", ground: &["bedrock", "dirt", "grass_block"], changes: 7, relief: 0 },
    Scene { name: "pond", biome: "minecraft:snowy_plains", ground: &["stone", "dirt", "water"], changes: 60, relief: 0 },
    Scene { name: "mycelium", biome: "minecraft:plains", ground: &["dirt", "stone", "stone", "stone", "mycelium"], changes: 90, relief: 0 },
    Scene { name: "hills", biome: "minecraft:plains", ground: &["stone", "dirt", "dirt", "grass_block"], changes: 250, relief: 5 },
    Scene { name: "cliffs", biome: "minecraft:snowy_plains", ground: &["stone", "dirt", "grass_block"], changes: 300, relief: 23 },
    Scene { name: "warm pond", biome: "minecraft:plains", ground: &["stone", "dirt", "water"], changes: 120, relief: 0 },
];

const PLACED: [&str; 9] = ["dirt", "air", "grass_block", "stone", "snow", "water", "wheat", "glowstone", "oak_leaves"];

fn tick_plainly(level: &mut Level, (x, z): (i32, i32), rules: &ChunkTickRules) {
    let (min_x, min_z) = (x << 4, z << 4);
    for _ in 0..rules.speed {
        if level.random.next_int_bounded(PRECIPITATION_CHANCE) == 0 {
            let pos = level.block_random_pos([min_x, 0, min_z]);
            level.tick_precipitation(pos, rules);
        }
    }
    let mut walk = SectionWalk { index: 0, remaining: None, sections: level.dimension_type.section_count(), min_section: level.min_y() >> 4, min_x, min_z };
    loop {
        let chunk = level.chunks.get(&(x, z)).map(|slot| std::sync::Arc::clone(&slot.chunk)).expect("a shell's chunks stay loaded");
        let Some((state, pos)) = walk.next_ticking(&chunk, &mut level.rand_value, rules.speed) else {
            return;
        };
        drop(chunk);
        level.random_tick(state, pos, rules);
    }
}

fn rise(scene: &Scene, x: i32, z: i32) -> i32 {
    if scene.relief == 0 { 0 } else { ((x >> 2) * 3 + (z >> 1)).rem_euclid(scene.relief) }
}

fn shell(scene: &Scene) -> Shell {
    let mut shell = Shell::with("overworld", scene.biome, 63);
    let layers: Vec<BlockState> = scene.ground.iter().map(|name| state(&format!("minecraft:{name}"))).collect();
    let reach = (-RADIUS * 16)..(RADIUS + 1) * 16;
    for (y, &layer) in (FLOOR..).zip(&layers) {
        for x in reach.clone() {
            for z in reach.clone() {
                shell.raw_set([x, y + rise(scene, x, z), z], layer);
            }
        }
    }
    for x in reach.clone() {
        for z in reach.clone() {
            for y in FLOOR..FLOOR + rise(scene, x, z) {
                shell.raw_set([x, y, z], layers[0]);
            }
        }
    }
    shell.start();
    shell.level.rand_value = 7;
    shell
}

fn change(shells: &mut [Shell; 2], scene: &Scene, draw: &mut LegacyRandom) {
    let span = (RADIUS * 2 + 1) * 16;
    let top = FLOOR + scene.ground.len() as i32;
    let pos: Pos = [draw.next_int_bounded(span) - RADIUS * 16, top - 3 + draw.next_int_bounded(5 + scene.relief), draw.next_int_bounded(span) - RADIUS * 16];
    let placed = state(&format!("minecraft:{}", PLACED[draw.next_int_bounded(PLACED.len() as i32) as usize]));
    let (rain, darkness) = (f32::from(u8::from(draw.next_int_bounded(4) == 0)), draw.next_int_bounded(3) * 5);
    for shell in shells {
        shell.level.set_block(pos, placed, UPDATE_ALL);
        shell.level.weather.rain = rain;
        shell.level.weather.old_rain = rain;
        shell.level.sky_darken = darkness;
        shell.level.update_light();
    }
}

fn follow(scene: &Scene) {
    let mut shells = [shell(scene), shell(scene)];
    let mut rules = ChunkTickRules::read(&GameRules::load(None).value);
    let order: Vec<(i32, i32)> = (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))).collect();
    let mut plans = TickPlans::default();
    order.iter().for_each(|&chunk| plans.add(chunk));
    let mut draw = LegacyRandom::new(41);
    let mut spread = 0;
    for step in 0..STEPS {
        if step % scene.changes == 0 {
            change(&mut shells, scene, &mut draw);
            rules.speed = [3, 3, 3, 1, 40][draw.next_int_bounded(5) as usize];
        }
        let [plain, planned] = &mut shells;
        plain.level.chunk_reads.forget_recent();
        planned.level.chunk_reads.forget_recent();
        order.iter().for_each(|&chunk| tick_plainly(&mut plain.level, chunk, &rules));
        planned.level.tick_planned_chunks(&mut plans, &rules);
        let seen = |level: &mut Level| (level.random.state(), level.rand_value, level.chunk_reads.take_touched(), std::mem::take(&mut level.blocks.log));
        let expected = seen(&mut plain.level);
        assert_eq!(expected, seen(&mut planned.level), "{} at {step}", scene.name);
        if !expected.3.is_empty() {
            spread += 1;
            plain.level.update_light();
            planned.level.update_light();
        }
    }
    assert!(spread > 10, "{} changed in {spread} steps", scene.name);
}

#[test]
fn planned_chunks_tick_like_plain_ones() {
    SCENES.iter().for_each(follow);
}
