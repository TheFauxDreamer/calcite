use std::sync::OnceLock;

use calcite_data::{BlockState, Direction};
use calcite_java::mth::{ceil, floor};
use calcite_nbt::{Compound, Tag};
use calcite_random::{LegacyRandom, RandomSource};

use crate::chunk::ChunkEntity;
use crate::feature::level::{FeatureLevel, LevelReader};
use crate::feature::blocks::{HORIZONTAL, block, offset, shuffle, tag, try_with, with_flag};
use crate::feature::betterend::{self, landmarks};
use crate::feature::defs::SpikeDef;
use crate::template::TemplateLevel;

const UPDATE_ALL: u32 = 3;

pub type Crystal = (bool, Option<[i32; 3]>);

pub(in crate::feature) fn crystal_data((invulnerable, beam_target): Crystal) -> Compound {
    let mut data = Compound::new();
    if let Some(target) = beam_target {
        data.insert("beam_target".to_owned(), Tag::IntArray(target.to_vec()));
    }
    if invulnerable {
        data.insert("Invulnerable".to_owned(), Tag::Byte(1));
    }
    data
}
const UPDATE_CLIENTS: u32 = 2;
const SPIKES: i32 = 10;
const CHORUS_SPREAD: i32 = 8;

pub fn island<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    let end_stone = block("minecraft:end_stone").default_state();
    let mut size = random.next_int_bounded(3) as f32 + 4.0;
    let mut y = 0;
    while size > 0.5 {
        for x in floor(f64::from(-size))..=ceil(size) {
            for z in floor(f64::from(-size))..=ceil(size) {
                if ((x * x + z * z) as f32) <= (size + 1.0) * (size + 1.0) {
                    level.set_block(random, offset(origin, x, y, z), end_stone, UPDATE_ALL);
                }
            }
        }
        size -= random.next_int_bounded(2) as f32 + 0.5;
        y -= 1;
    }
    true
}

/// Where Better End's settings put the arrival platform of the End, None for none at all.
static MOVED_PLATFORM: OnceLock<Option<[i32; 3]>> = OnceLock::new();

/// Better End's `EndPlatformFeatureMixin`: every End platform is built at the arrival point instead, or nowhere.
pub fn move_platform(arrival: Option<[i32; 3]>) {
    MOVED_PLATFORM.set(arrival).expect("the settings are read once");
}

pub fn platform<L: FeatureLevel>(region: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    if let Some(moved) = MOVED_PLATFORM.get() {
        if let Some(arrival) = *moved {
            moved_platform(region, random, offset(arrival, 0, -1, 0));
        }
        return true;
    }
    let obsidian = block("minecraft:obsidian");
    let air = block("minecraft:air");
    for dz in -2..=2 {
        for dx in -2..=2 {
            for dy in -1..3 {
                let position = offset(origin, dx, dy, dz);
                let wanted = if dy == -1 { obsidian } else { air };
                if region.block(position).block() != wanted {
                    region.set_block(random, position, wanted.default_state(), UPDATE_ALL);
                }
            }
        }
    }
    true
}

/// `TerrainGenerator.makeObsidianPlatform`, of which only what lies near the chunk at hand can be built.
fn moved_platform<L: FeatureLevel>(region: &mut L, random: &mut L::Random, origin: [i32; 3]) {
    for (heights, name) in [(0..3, "minecraft:air"), (-1..0, "minecraft:obsidian")] {
        for dz in -2..=2 {
            for dy in heights.clone() {
                for dx in -2..=2 {
                    region.set_block(random, offset(origin, dx, dy, dz), block(name).default_state(), UPDATE_ALL);
                }
            }
        }
    }
}

pub fn void_start_platform<L: FeatureLevel>(region: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    let [chunk_x, chunk_z] = [origin[0] >> 4, origin[2] >> 4];
    if chunk_x.abs().max(chunk_z.abs()) > 1 {
        return true;
    }
    let center = [8, origin[1] + 3, 8];
    for z in chunk_z << 4..=(chunk_z << 4) + 15 {
        for x in chunk_x << 4..=(chunk_x << 4) + 15 {
            if (center[0] - x).abs().max((center[2] - z).abs()) <= 16 {
                let position = [x, center[1], z];
                let name = if position == center { "minecraft:cobblestone" } else { "minecraft:stone" };
                region.set_block(random, position, block(name).default_state(), UPDATE_CLIENTS);
            }
        }
    }
    true
}

pub fn gateway<L: FeatureLevel>(region: &mut L, random: &mut L::Random, origin: [i32; 3], exit: Option<[i32; 3]>, exact: bool) -> bool {
    let bedrock = block("minecraft:bedrock").default_state();
    for z in -1..=1 {
        for y in -2..=2 {
            for x in -1..=1 {
                let position = offset(origin, x, y, z);
                let (same_x, same_y, same_z, end) = (x == 0, y == 0, z == 0, y.abs() == 2);
                if same_x && same_y && same_z {
                    region.set_block(random, position, block("minecraft:end_gateway").default_state(), UPDATE_ALL);
                    if let Some(target) = exit {
                        region.set_gateway_exit(position, target, exact);
                    }
                } else if same_y {
                    region.set_block(random, position, BlockState::AIR, UPDATE_ALL);
                } else if end && same_x && same_z || (same_x || same_z) && !end {
                    region.set_block(random, position, bedrock, UPDATE_ALL);
                } else {
                    region.set_block(random, position, BlockState::AIR, UPDATE_ALL);
                }
            }
        }
    }
    true
}

pub fn chorus_connected<L: LevelReader + ?Sized>(region: &L, position: [i32; 3]) -> BlockState {
    let plant = block("minecraft:chorus_plant");
    let flower = block("minecraft:chorus_flower");
    let joins = |state: BlockState| state.block() == plant || state.block() == flower;
    let down = region.block(Direction::Down.relative(position));
    let mut state = with_flag(
        plant.default_state(),
        "down",
        joins(down) || tag("minecraft:supports_chorus_plant").contains(down.block()),
    );
    if betterend::on_end_stones(down) {
        state = with_flag(state, "down", true);
    }
    for direction in [Direction::Up, Direction::North, Direction::East, Direction::South, Direction::West] {
        state = with_flag(state, direction.name(), joins(region.block(direction.relative(position))));
    }
    state
}

fn neighbors_empty<L: FeatureLevel>(region: &L, position: [i32; 3], ignore: Option<Direction>) -> bool {
    HORIZONTAL
        .iter()
        .all(|&direction| Some(direction) == ignore || region.is_empty_block(direction.relative(position)))
}

pub fn chorus_plant<L: FeatureLevel>(region: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    let below = region.block(Direction::Down.relative(origin));
    if region.is_empty_block(origin) && betterend::is_chorus_nylium(below) {
        let spread = 8 + random.next_int_bounded(9);
        generate_chorus(region, random, origin, spread);
        let bottom = region.block(origin);
        if bottom.block() == block("minecraft:chorus_plant") {
            region.set_block(random, origin, with_flag(bottom, "down", true), betterend::fill::SILENT);
        }
        return true;
    }
    if !region.is_empty_block(origin) || !tag("minecraft:supports_chorus_plant").contains(below.block()) {
        return false;
    }
    generate_chorus(region, random, origin, CHORUS_SPREAD);
    true
}

fn generate_chorus<L: FeatureLevel>(region: &mut L, random: &mut L::Random, origin: [i32; 3], spread: i32) {
    let state = chorus_connected(region, origin);
    region.set_block(random, origin, state, UPDATE_CLIENTS);
    grow(region, origin, random, (origin, spread), 0);
}

fn grow<L: FeatureLevel>(region: &mut L, current: [i32; 3], random: &mut L::Random, (start, spread): ([i32; 3], i32), depth: i32) {
    let mut height = random.next_int_bounded(4) + 1;
    if depth == 0 {
        height += 1;
    }
    for index in 0..height {
        let target = offset(current, 0, index + 1, 0);
        if !neighbors_empty(region, target, None) {
            return;
        }
        let state = chorus_connected(region, target);
        region.set_block(random, target, state, UPDATE_CLIENTS);
        let under = offset(target, 0, -1, 0);
        let state = chorus_connected(region, under);
        region.set_block(random, under, state, UPDATE_CLIENTS);
    }
    let mut placed_stem = false;
    if depth < 4 {
        let mut stems = random.next_int_bounded(4);
        if depth == 0 {
            stems += 1;
        }
        for _ in 0..stems {
            let direction = HORIZONTAL[random.next_int_bounded(4) as usize];
            let target = direction.relative(offset(current, 0, height, 0));
            if (target[0] - start[0]).abs() < spread
                && (target[2] - start[2]).abs() < spread
                && region.is_empty_block(target)
                && region.is_empty_block(offset(target, 0, -1, 0))
                && neighbors_empty(region, target, Some(direction.opposite()))
            {
                placed_stem = true;
                let state = chorus_connected(region, target);
                region.set_block(random, target, state, UPDATE_CLIENTS);
                let back = direction.opposite().relative(target);
                let state = chorus_connected(region, back);
                region.set_block(random, back, state, UPDATE_CLIENTS);
                grow(region, target, random, (start, spread), depth + 1);
            }
        }
    }
    if !placed_stem {
        let flower = try_with(block("minecraft:chorus_flower").default_state(), "age", "5");
        region.set_block(random, offset(current, 0, height, 0), flower, UPDATE_CLIENTS);
    }
}

pub fn spikes_for(seed: i64) -> Vec<SpikeDef> {
    let key = LegacyRandom::new(seed).next_long() & 65535;
    let mut sizes: Vec<i32> = (0..SPIKES).collect();
    shuffle(&mut sizes, &mut LegacyRandom::new(key));
    (0..SPIKES)
        .map(|index| {
            let angle = 2.0 * (-std::f64::consts::PI + std::f64::consts::PI / 10.0 * f64::from(index));
            let size = sizes[index as usize];
            SpikeDef {
                x: floor(42.0 * calcite_math::cos(angle)),
                z: floor(42.0 * calcite_math::sin(angle)),
                radius: 2 + size / 3,
                height: 76 + size * 3,
                guarded: size == 1 || size == 2,
            }
        })
        .collect()
}

pub fn spikes<L: TemplateLevel>(listed: &[SpikeDef], crystal: Crystal, region: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    let changes = landmarks::changes();
    if changes.is_some_and(|changes| !changes.pillars) {
        return false;
    }
    let generated;
    let spikes = if listed.is_empty() {
        generated = spikes_for(region.seed());
        &generated[..]
    } else {
        listed
    };
    for spike in spikes {
        if spike.x >> 4 == origin[0] >> 4 && spike.z >> 4 == origin[2] >> 4 {
            match changes {
                Some(changes) => landmarks::place_spike(changes, region, random, spike, crystal),
                None => place_spike(region, random, spike, crystal),
            }
        }
    }
    true
}

fn place_spike<L: FeatureLevel>(region: &mut L, random: &mut L::Random, spike: &SpikeDef, crystal: Crystal) {
    let obsidian = block("minecraft:obsidian").default_state();
    let radius = spike.radius;
    for z in spike.z - radius..=spike.z + radius {
        for y in region.min_y()..=spike.height + 10 {
            for x in spike.x - radius..=spike.x + radius {
                let distance = f64::from(x - spike.x).powi(2) + f64::from(z - spike.z).powi(2);
                if distance <= f64::from(radius * radius + 1) && y < spike.height {
                    region.set_block(random, [x, y, z], obsidian, UPDATE_ALL);
                } else if y > 65 {
                    region.set_block(random, [x, y, z], BlockState::AIR, UPDATE_ALL);
                }
            }
        }
    }
    if spike.guarded {
        cage(region, random, spike);
    }
    let yaw = random.next_float() * 360.0;
    let position = [f64::from(spike.x) + 0.5, f64::from(spike.height + 1), f64::from(spike.z) + 0.5];
    region.add_entity(ChunkEntity { kind: "minecraft:end_crystal", position, rotation: [yaw, 0.0], data: crystal_data(crystal) });
    let crystal = [spike.x, spike.height + 1, spike.z];
    region.set_block(random, offset(crystal, 0, -1, 0), block("minecraft:bedrock").default_state(), UPDATE_ALL);
    region.set_block(random, crystal, block("minecraft:fire").default_state(), UPDATE_ALL);
}

fn cage<L: FeatureLevel>(region: &mut L, random: &mut L::Random, spike: &SpikeDef) {
    for ([dx, dy, dz], state) in cage_bars(block("minecraft:iron_bars").default_state()) {
        region.set_block(random, [spike.x + dx, spike.height + dy, spike.z + dz], state, UPDATE_ALL);
    }
}

pub(in crate::feature) fn cage_bars(bars: BlockState) -> Vec<([i32; 3], BlockState)> {
    let mut cage = Vec::new();
    for dx in -2i32..=2 {
        for dz in -2i32..=2 {
            for dy in 0..=3 {
                let (x_side, z_side, top) = (dx.abs() == 2, dz.abs() == 2, dy == 3);
                if !(x_side || z_side || top) {
                    continue;
                }
                let x_edge = dx == -2 || dx == 2 || top;
                let z_edge = dz == -2 || dz == 2 || top;
                let state = with_flag(bars, "north", x_edge && dz != -2);
                let state = with_flag(state, "south", x_edge && dz != 2);
                let state = with_flag(state, "west", z_edge && dx != -2);
                let state = with_flag(state, "east", z_edge && dx != 2);
                cage.push(([dx, dy, dz], state));
            }
        }
    }
    cage
}
