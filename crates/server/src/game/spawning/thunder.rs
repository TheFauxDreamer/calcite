use std::sync::LazyLock;

use calcite_data::{entity_type_id, poi_types};
use calcite_lighting::LightLayer;
use calcite_random::RandomSource;
use calcite_world::{Clocks, HeightmapKind, Occupancy};

use super::natural::Spawning;
use super::placement::in_block_tag;
use super::rules::is_thundering;
use crate::game::entities::mob::dead_or_dying;
use crate::game::entities::mob::equine::arm_trap;
use crate::game::entities::{Behavior, Member, create_entity};
use crate::game::shared::next_id;
use crate::physics::Aabb;

const THUNDER_ONE_IN: i32 = 100_000;
const ROD_RANGE: i32 = 128;
const SEARCH_MARGIN: f64 = 3.0;
const FULL_SKY: i32 = 15;
const TRAP_SCALE: f64 = 0.01;
const LIGHTNING_RODS: &str = "minecraft:lightning_rods";
const LIGHTNING_ROD_POI: &str = "minecraft:lightning_rod";
const LIGHTNING_BOLT: &str = "minecraft:lightning_bolt";
const SKELETON_HORSE: &str = "minecraft:skeleton_horse";

static ROD_POI: LazyLock<Option<u16>> =
    LazyLock::new(|| poi_types().iter().position(|kind| kind.name == LIGHTNING_ROD_POI).map(|index| index as u16));

pub struct ThunderRules<'a> {
    pub difficulty: u8,
    pub spawn_mobs: bool,
    pub clocks: &'a Clocks,
}

fn block_of(position: [f64; 3]) -> [i32; 3] {
    position.map(|value| value.floor() as i32)
}

impl Spawning<'_> {
    pub fn tick_thunder(&mut self, (chunk_x, chunk_z): (i32, i32), rules: &ThunderRules) {
        let level = &mut *self.level;
        if !(level.weather.is_raining() && is_thundering(level) && level.random.next_int_bounded(THUNDER_ONE_IN) == 0) {
            return;
        }
        let start = level.block_random_pos([chunk_x << 4, 0, chunk_z << 4]);
        let pos = self.lightning_target(start);
        if !self.level.is_raining_at(pos) {
            return;
        }
        let trap = rules.spawn_mobs && self.level.random.next_double() < f64::from(self.effective_difficulty(pos, rules)) * TRAP_SCALE && {
            let below = self.level.block([pos[0], pos[1] - 1, pos[2]]);
            !in_block_tag(LIGHTNING_RODS, below)
        };
        if trap {
            self.spawn_trap_horse(pos);
        }
        self.spawn_bolt(pos, trap);
    }

    pub(super) fn effective_difficulty(&self, pos: [i32; 3], rules: &ThunderRules) -> f32 {
        self.level.effective_difficulty(rules.difficulty, rules.clocks, pos)
    }

    fn spawn_trap_horse(&mut self, [x, y, z]: [i32; 3]) {
        let Some(mut horse) = entity_type_id(SKELETON_HORSE).and_then(|kind| create_entity(kind, next_id(self.ids))) else {
            return;
        };
        arm_trap(&mut horse);
        horse.snap_to([f64::from(x), f64::from(y), f64::from(z)]);
        let id = horse.id;
        self.entities.insert(horse);
        self.spawned.push(id);
    }

    pub(super) fn spawn_bolt(&mut self, [x, y, z]: [i32; 3], visual_only: bool) {
        let Some(kind) = entity_type_id(LIGHTNING_BOLT) else {
            return;
        };
        let Some(mut bolt) = create_entity(kind, next_id(self.ids)) else {
            return;
        };
        bolt.snap_to([f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5]);
        if let Behavior::Lightning(state) = &mut bolt.behavior {
            state.visual_only = visual_only;
        }
        let id = bolt.id;
        self.entities.insert(bolt);
        self.spawned.push(id);
    }

    pub(super) fn lightning_target(&mut self, [x, _, z]: [i32; 3]) -> [i32; 3] {
        let level = &*self.level;
        let center = [x, level.height(HeightmapKind::MotionBlocking, x, z), z];
        let kind = *ROD_POI;
        let surface = |[rx, ry, rz]: [i32; 3]| ry == level.height(HeightmapKind::WorldSurface, rx, rz) - 1;
        let rod = level.poi.borrow_mut().find_closest(&|found| Some(found) == kind, surface, center, ROD_RANGE, Occupancy::Any);
        if let Some([rx, ry, rz]) = rod {
            return [rx, ry + 1, rz];
        }
        let max_y = level.min_y() + level.dimension_type.height - 1;
        let area = Aabb {
            min: [f64::from(x) - SEARCH_MARGIN, f64::from(center[1]) - SEARCH_MARGIN, f64::from(z) - SEARCH_MARGIN],
            max: [f64::from(x + 1) + SEARCH_MARGIN, f64::from(max_y + 2) + SEARCH_MARGIN, f64::from(z + 1) + SEARCH_MARGIN],
        };
        let targets = self.living_under_sky(&area);
        if !targets.is_empty() {
            let index = self.level.random.next_int_bounded(targets.len() as i32) as usize;
            return targets[index];
        }
        if center[1] == self.level.min_y() - 1 { [x, center[1] + 2, z] } else { center }
    }

    fn living_under_sky(&self, area: &Aabb) -> Vec<[i32; 3]> {
        let open = |block: [i32; 3]| self.level.brightness(LightLayer::Sky, block) >= FULL_SKY;
        let mut found = Vec::new();
        for member in self.entities.members_near(area) {
            let block = match member {
                Member::Player(connection) => self
                    .players
                    .all()
                    .iter()
                    .find(|player| player.connection == Some(connection) && player.alive && player.area.intersects(area))
                    .map(|player| block_of(player.position)),
                Member::Entity(id) => self
                    .entities
                    .get(id)
                    .filter(|entity| matches!(entity.behavior, Behavior::Mob(_)) && !entity.removed && !dead_or_dying(entity))
                    .filter(|entity| entity.body.area(entity.size()).intersects(area))
                    .map(|entity| block_of(entity.body.position)),
            };
            if let Some(block) = block.filter(|&block| open(block)) {
                found.push(block);
            }
        }
        found
    }
}
