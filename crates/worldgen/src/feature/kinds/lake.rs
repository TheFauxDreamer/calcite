use std::sync::OnceLock;

use calcite_data::{Block, BlockState};
use calcite_random::RandomSource;

use crate::feature::aether::kinds::can_replace;
use crate::feature::blocks::tag;
use crate::feature::level::FeatureLevel;
use crate::feature::defs::{AetherLakeDef, LakeDef};
use crate::feature::kinds::freeze::should_freeze;
use crate::feature::traits::{fluid, is_liquid, is_solid};

const DIRT: &str = "minecraft:dirt";

struct Known {
    cave_air: BlockState,
    ice: BlockState,
}

fn known() -> &'static Known {
    static KNOWN: OnceLock<Known> = OnceLock::new();
    KNOWN.get_or_init(|| {
        let state = |name: &str| Block::from_name(name).unwrap_or_else(|| panic!("{name} is a block")).default_state();
        Known {
            cave_air: state("minecraft:cave_air"),
            ice: state("minecraft:ice"),
        }
    })
}

fn cell(x: i32, z: i32, y: i32) -> usize {
    ((x * 16 + z) * 8 + y) as usize
}

fn is_edge(grid: &[bool; 2048], x: i32, z: i32, y: i32) -> bool {
    !grid[cell(x, z, y)]
        && (x < 15 && grid[cell(x + 1, z, y)]
            || x > 0 && grid[cell(x - 1, z, y)]
            || z < 15 && grid[cell(x, z + 1, y)]
            || z > 0 && grid[cell(x, z - 1, y)]
            || y < 7 && grid[cell(x, z, y + 1)]
            || y > 0 && grid[cell(x, z, y - 1)])
}

fn carved(random: &mut impl RandomSource) -> [bool; 2048] {
    let mut grid = [false; 2048];
    let spots = random.next_int_bounded(4) + 4;
    for _ in 0..spots {
        let xr = random.next_double() * 6.0 + 3.0;
        let yr = random.next_double() * 4.0 + 2.0;
        let zr = random.next_double() * 6.0 + 3.0;
        let xp = random.next_double() * (16.0 - xr - 2.0) + 1.0 + xr / 2.0;
        let yp = random.next_double() * (8.0 - yr - 4.0) + 2.0 + yr / 2.0;
        let zp = random.next_double() * (16.0 - zr - 2.0) + 1.0 + zr / 2.0;
        for x in 1..15 {
            for z in 1..15 {
                for y in 1..7 {
                    let xd = (f64::from(x) - xp) / (xr / 2.0);
                    let yd = (f64::from(y) - yp) / (yr / 2.0);
                    let zd = (f64::from(z) - zp) / (zr / 2.0);
                    if xd * xd + yd * yd + zd * zd < 1.0 {
                        grid[cell(x, z, y)] = true;
                    }
                }
            }
        }
    }
    grid
}

pub fn place<L: FeatureLevel>(def: &LakeDef, region: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    if origin[1] <= region.min_y() + 4 {
        return false;
    }
    let origin = [origin[0] - 8, origin[1] - 4, origin[2] - 8];
    let at = |x: i32, y: i32, z: i32| [origin[0] + x, origin[1] + y, origin[2] + z];
    let grid = carved(random);
    let liquid = def.fluid.state(region, random, origin);
    for x in 0..16 {
        for z in 0..16 {
            for y in 0..8 {
                if !is_edge(&grid, x, z, y) {
                    continue;
                }
                let position = at(x, y, z);
                let state = region.block(position);
                if y >= 4 && is_liquid(state) {
                    return false;
                }
                if y < 4 && !is_solid(state) && state != liquid {
                    return false;
                }
                if !def.can_place.test(region, position) {
                    return false;
                }
            }
        }
    }
    let known = known();
    for x in 0..16 {
        for z in 0..16 {
            for y in 0..8 {
                let position = at(x, y, z);
                if grid[cell(x, z, y)] && def.can_replace.test(region, position) {
                    let air = y >= 4;
                    region.set_block(random, position, if air { known.cave_air } else { liquid }, 2);
                    if air {
                        region.schedule_tick(position, known.cave_air.block(), 0);
                        region.mark_above_for_post_processing(position);
                    }
                }
            }
        }
    }
    let barrier = def.barrier.state(region, random, origin);
    if !barrier.is_air() {
        for x in 0..16 {
            for z in 0..16 {
                for y in 0..8 {
                    if is_edge(&grid, x, z, y) && (y < 4 || random.next_int_bounded(2) != 0) {
                        let position = at(x, y, z);
                        if is_solid(region.block(position)) && def.can_replace_with_barrier.test(region, position) {
                            region.set_block(random, position, barrier, 2);
                            region.mark_above_for_post_processing(position);
                        }
                    }
                }
            }
        }
    }
    if fluid(liquid).is_water() {
        for x in 0..16 {
            for z in 0..16 {
                let position = at(x, 4, z);
                if should_freeze(region, region.biome(position), position) && def.can_replace.test(region, position) {
                    region.set_block(random, position, known.ice, 2);
                }
            }
        }
    }
    true
}

pub fn place_aether<L: FeatureLevel>(def: &AetherLakeDef, region: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    if origin[1] <= region.min_y() + 4 {
        return false;
    }
    let origin = below(origin, 4);
    let at = |x: i32, y: i32, z: i32| [origin[0] + x, origin[1] + y, origin[2] + z];
    let grid = carved(random);
    let liquid = def.fluid.state(region, random, origin);
    for x in 0..16 {
        for z in 0..16 {
            for y in 0..8 {
                if !is_edge(&grid, x, z, y) {
                    continue;
                }
                let state = region.block(at(x, y, z));
                if y >= 4 && is_liquid(state) || y < 4 && !is_solid(state) && state != liquid {
                    return false;
                }
            }
        }
    }
    let known = known();
    for x in 0..16 {
        for z in 0..16 {
            for y in 0..8 {
                let position = at(x, y, z);
                if grid[cell(x, z, y)] && can_replace(region.block(position)) {
                    let air = y >= 4;
                    region.set_block(random, position, if air { known.cave_air } else { liquid }, 2);
                    if air {
                        region.schedule_tick(position, known.cave_air.block(), 0);
                        region.mark_above_for_post_processing(position);
                    }
                }
            }
        }
    }
    let top = def.top.state(region, random, origin);
    if !top.is_air() {
        for x in 0..16 {
            for z in 0..16 {
                for y in 4..8 {
                    let position = at(x, y - 1, z);
                    if grid[cell(x, z, y)] && tag(DIRT).contains(region.block(position).block()) && region.sky_light(at(x, y, z)) > 0 {
                        region.set_block(random, position, top, 2);
                    }
                }
            }
        }
    }
    if fluid(liquid).is_water() {
        for x in 0..16 {
            for z in 0..16 {
                let position = at(x, 4, z);
                if should_freeze(region, region.biome(position), position) && can_replace(region.block(position)) {
                    region.set_block(random, position, known.ice, 2);
                }
            }
        }
    }
    true
}

fn below([x, y, z]: [i32; 3], distance: i32) -> [i32; 3] {
    [x, y - distance, z]
}
