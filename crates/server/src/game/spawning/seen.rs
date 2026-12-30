use calcite_data::{BlockState, DimensionType, Direction, Placement, spawn_type};
use calcite_lighting::LightLayer;
use calcite_physics::SupportType;
use calcite_random::LegacyRandom;
use calcite_world::HeightmapKind;
use calcite_worldgen::feature::LevelReader;

use super::placement::{is_spawn_position_ok, remembered_foothold};
use super::space::{SpawnSpace, SpawnView};
use crate::physics::Aabb;
use crate::world::{Ground, Level, LightReader};

const FULL_SKY: i32 = 15;

pub struct Seen<'a> {
    pub level: &'a mut Level,
    pub ground: &'a Ground,
}

impl Seen<'_> {
    pub fn level_biome(&self, pos: [i32; 3]) -> Option<u32> {
        self.ground.biome().filter(|_| self.ground.holds(pos[0], pos[2])).or_else(|| self.level.level_biome(pos))
    }

    pub fn lacks_structures(&self, pos: [i32; 3]) -> bool {
        self.ground.lacks_structures() && self.ground.holds(pos[0], pos[2])
    }

    pub fn is_even(&self, y: i32) -> bool {
        self.ground.is_even(y) && self.level.is_inside_build_height(y + 1)
    }

    pub fn is_position_ok(&self, kind: usize, pos: [i32; 3]) -> bool {
        let Some(floor) = self.ground.floor().filter(|_| self.is_even(pos[1]) && self.ground.holds(pos[0], pos[2])) else {
            return is_spawn_position_ok(self, kind, pos);
        };
        if spawn_type(kind).placement == Placement::NoRestrictions {
            return true;
        }
        self.touch();
        remembered_foothold(floor, kind, || is_spawn_position_ok(self, kind, pos))
    }

    fn touch(&self) {
        if self.ground.can_spawn_entities() {
            self.level.chunk_reads.touch(self.ground.pos, || false);
        } else {
            self.level.touch_chunk(self.ground.pos);
        }
    }

    fn is_bright(&self, [x, y, z]: [i32; 3]) -> bool {
        self.ground.is_bright(y) && self.ground.holds(x, z)
    }
}

impl LightReader for Seen<'_> {
    fn raw_brightness_at(&self, pos: [i32; 3], sky_darken: i32) -> i32 {
        if self.is_bright(pos) { (FULL_SKY - sky_darken).max(0) } else { self.level.raw_brightness_at(pos, sky_darken) }
    }

    fn sky_darkening(&self) -> i32 {
        self.level.sky_darkening()
    }

    fn dimension(&self) -> &'static DimensionType {
        self.level.dimension()
    }
}

impl SpawnView for Seen<'_> {
    fn block(&self, pos: [i32; 3]) -> BlockState {
        let [x, y, z] = pos;
        let known = self.ground.state(y).filter(|_| self.ground.holds(x, z) && self.level.is_inside_build_height(y));
        match known {
            Some(state) => {
                self.touch();
                state
            }
            None => self.level.block(pos),
        }
    }

    fn face_sturdy_up(&self, pos: [i32; 3]) -> bool {
        self.level.face_sturdy(self.block(pos), pos, Direction::Up, SupportType::Full)
    }

    fn redstone_conductor(&self, pos: [i32; 3]) -> bool {
        LevelReader::redstone_conductor(&*self.level, self.block(pos), pos)
    }

    fn collision_shape_full_block(&self, state: BlockState, pos: [i32; 3]) -> bool {
        LevelReader::collision_shape_full_block(&*self.level, state, pos)
    }

    fn brightness(&self, layer: LightLayer, pos: [i32; 3]) -> i32 {
        if !self.is_bright(pos) {
            return self.level.brightness(layer, pos);
        }
        match layer {
            LightLayer::Sky => FULL_SKY,
            LightLayer::Block => 0,
        }
    }

    fn height(&self, kind: HeightmapKind, x: i32, z: i32) -> i32 {
        let known = self.ground.surface().filter(|_| matches!(kind, HeightmapKind::WorldSurface) && self.ground.holds(x, z));
        known.unwrap_or_else(|| self.level.height(kind, x, z))
    }

    fn biome_id(&self, pos: [i32; 3]) -> Option<u32> {
        self.ground.biome().filter(|_| self.ground.holds(pos[0], pos[2])).or_else(|| self.level.biome_id(pos))
    }

    fn sea_level(&self) -> i32 {
        self.level.sea_level
    }

    fn min_y(&self) -> i32 {
        self.level.min_y()
    }

    fn thundering(&self) -> bool {
        self.level.is_thundering()
    }

    fn surface_slime_chance(&self, pos: [i32; 3]) -> f32 {
        self.level.surface_slime_chance(pos)
    }

    fn seed(&self) -> i64 {
        self.level.world_seed
    }

    fn inside_border(&self, x: f64, z: f64) -> bool {
        self.level.inside_border(x, z)
    }

    fn no_collision(&self, area: Aabb) -> bool {
        self.level.no_collision(area)
    }

    fn contains_any_liquid(&self, area: &Aabb) -> bool {
        self.level.contains_any_liquid(area)
    }

    fn dark_outside(&self) -> bool {
        SpawnView::dark_outside(&*self.level)
    }

    fn has_structure_piece_of(&self, pos: [i32; 3], entries: &[&str]) -> bool {
        SpawnView::has_structure_piece_of(&*self.level, pos, entries)
    }

    fn block_entities_near(&self, pos: [i32; 3], radius: i32) -> Vec<[i32; 3]> {
        SpawnView::block_entities_near(&*self.level, pos, radius)
    }

    fn picked_item(&self, pos: [i32; 3]) -> calcite_items::ItemStack {
        SpawnView::picked_item(&*self.level, pos)
    }
}

impl SpawnSpace for Seen<'_> {
    type Random = LegacyRandom;

    fn random(&mut self) -> &mut LegacyRandom {
        &mut self.level.random
    }
}
