use std::sync::LazyLock;

use calcite_data::Block;

use super::World;
use super::blocks::{Pos, UPDATE_ALL, UPDATE_LIMIT, named};
use crate::modded::betterend::config::config;

const END_SPAWN_POINT: Pos = [100, 50, 0];
const REACH: i32 = 2;
const FLOOR: i32 = -1;
const HEADROOM: i32 = 3;

static OBSIDIAN: LazyLock<Block> = LazyLock::new(|| named("minecraft:obsidian"));
static AIR: LazyLock<Block> = LazyLock::new(|| named("minecraft:air"));

/// Where the End's portals lead, which Better End's settings can move.
pub fn end_spawn_point() -> Pos {
    config().spawn.unwrap_or(END_SPAWN_POINT)
}

impl World {
    /// The platform below the arrival point, unless Better End's settings leave it out.
    pub fn create_end_platform(&mut self, level: usize) {
        let config = config();
        let [x, y, z] = end_spawn_point();
        if !config.obsidian_platform {
            return;
        }
        if config.spawn.is_some() {
            self.lay_end_platform(level, [x, y - 1, z]);
        } else {
            self.create_vanilla_platform(level, [x, y - 1, z]);
        }
    }

    /// `TerrainGenerator.makeObsidianPlatform`, which drops nothing of what was there.
    fn lay_end_platform(&mut self, level: usize, origin: Pos) {
        self.load_platform(level, origin);
        let level = &mut self.levels[level];
        for (heights, block) in [(0..HEADROOM, *AIR), (FLOOR..0, *OBSIDIAN)] {
            for dz in -REACH..=REACH {
                for dy in heights.clone() {
                    for dx in -REACH..=REACH {
                        level.set_block([origin[0] + dx, origin[1] + dy, origin[2] + dz], block.default_state(), UPDATE_ALL);
                    }
                }
            }
        }
    }

    fn load_platform(&mut self, level: usize, origin: Pos) {
        let low = [(origin[0] - REACH) >> 4, (origin[2] - REACH) >> 4];
        let high = [(origin[0] + REACH) >> 4, (origin[2] + REACH) >> 4];
        let chunks: Vec<(i32, i32)> = (low[0]..=high[0]).flat_map(|x| (low[1]..=high[1]).map(move |z| (x, z))).collect();
        self.load_full_now(level, &chunks);
    }

    fn create_vanilla_platform(&mut self, level: usize, origin: Pos) {
        self.load_platform(level, origin);
        let level = &mut self.levels[level];
        for dz in -REACH..=REACH {
            for dx in -REACH..=REACH {
                for dy in FLOOR..HEADROOM {
                    let pos = [origin[0] + dx, origin[1] + dy, origin[2] + dz];
                    let block = if dy == FLOOR { *OBSIDIAN } else { *AIR };
                    if level.block(pos).block() != block {
                        level.destroy_block(pos, true, UPDATE_LIMIT);
                        level.set_block(pos, block.default_state(), UPDATE_ALL);
                    }
                }
            }
        }
    }
}
