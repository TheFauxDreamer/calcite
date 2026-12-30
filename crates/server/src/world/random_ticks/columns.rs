use calcite_worldgen::Biome;
use calcite_worldgen::temperature::warm_enough_to_rain;
use calcite_world::{Chunk, HeightmapKind};

use super::plans::{Lesson, Plan};
use super::within_world;
use crate::world::Level;
use crate::world::chunk_map::ChunkPos;

const SECTION_BITS: u32 = 4;

impl Level {
    pub(super) fn passes_still_column(&self, plan: &mut Plan) -> bool {
        if self.weather.is_raining() {
            return false;
        }
        let still = match plan.still_columns() {
            Lesson::Known(still) => still,
            Lesson::Early => false,
            Lesson::Due => {
                let still = self.never_freezes(plan.pos);
                plan.learn_columns(still);
                still
            }
        };
        if still {
            self.touch_ticking_chunk(plan.pos);
        }
        still
    }

    fn never_freezes(&self, pos: ChunkPos) -> bool {
        let Some(chunk) = self.loaded_chunk(pos.0, pos.1).filter(|_| within_world(pos)) else {
            return false;
        };
        let dry_from = chunk.min_y + ((chunk.sections.iter().rposition(|section| section.fluids > 0).map_or(0, |index| index as i32 + 1)) << SECTION_BITS);
        (0..256).all(|column| {
            let (x, z) = (column & 15, column >> 4);
            let top = chunk.height(HeightmapKind::MotionBlocking, x, z);
            if !self.is_inside_build_height(top) {
                return false;
            }
            top >= dry_from || !is_open_water(chunk, [x, z], top) || self.is_warm_water(chunk, [x, z], top)
        })
    }

    fn is_warm_water(&self, chunk: &Chunk, [x, z]: [usize; 2], top: i32) -> bool {
        let id = chunk.biome([x as i32, top + 1, z as i32]);
        let below = [(chunk.x << SECTION_BITS) + x as i32, top, (chunk.z << SECTION_BITS) + z as i32];
        Biome::try_from(id).is_ok_and(|biome| warm_enough_to_rain(biome, below, self.sea_level))
    }
}

fn is_open_water(chunk: &Chunk, [x, z]: [usize; 2], top: i32) -> bool {
    let state = chunk.block(x, top, z);
    state.fluid().is_water_source() && state.is_liquid_block()
}
