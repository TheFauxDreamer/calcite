//! Better End's silk moths leaving their nests and hives, and drops that wait for whoever hurt a mob.

use calcite_data::BlockState;

use super::mob::betterend::{BetterEnd, Hive, SILK_MOTH, Slain};
use super::mob::{self, MobKind};
use super::create_entity;
use crate::game::Game;
use crate::game::command_blocks::y_rot;
use crate::game::play::body::Footstep;
use crate::game::sounds::{BLOCKS, sound_id};
use crate::physics::Aabb;
use crate::world::blocks::Pos;
use crate::world::interaction::facing;

const SEARCH: f64 = 16.0;
const MOST: usize = 6;
const PUSH: f64 = 0.4;
const CENTER: f64 = 0.5;
const EXIT_SOUND: &str = "minecraft:block.beehive.exit";

impl Game {
    /// The rest of `randomTick` of a silk moth's nest or hive, once there is room before it: one comes out, unless there
    /// are enough of them about.
    pub(in crate::game) fn silk_moth_leaves(&mut self, level: usize, pos: Pos, state: BlockState) {
        let (Some(kind), Some(facing)) = (calcite_data::entity_type_id(SILK_MOTH), facing(state)) else {
            return;
        };
        let area = Aabb::of_block(pos).inflate([SEARCH; 3]);
        let store = &self.entities[level];
        let moths = store.search(&area).into_iter().filter_map(|id| store.get(id)).filter(|entity| entity.kind == kind && !entity.removed && entity.bounding_box().intersects(&area)).count();
        if moths > MOST {
            return;
        }
        let Some(mut moth) = create_entity(kind, self.shared.next_entity_id()) else {
            return;
        };
        let step = facing.offset();
        moth.snap_to([0, 1, 2].map(|axis| f64::from(pos[axis] + step[axis]) + CENTER));
        moth.body.rotation = [y_rot(facing), 0.0];
        moth.body.delta = [f64::from(step[0]) * PUSH, 0.0, f64::from(step[2]) * PUSH];
        if let Some(MobKind::BetterEnd(BetterEnd::SilkMoth(own))) = mob::state_mut(&mut moth).map(|mob| &mut mob.kind) {
            own.hive = Some(Hive { pos, level: self.shared.world.levels[level].name.clone() });
        }
        self.spawn_entity(level, moth);
        let position = pos.map(|axis| f64::from(axis) + CENTER);
        self.play_footstep(level, &Footstep { sound: sound_id(EXIT_SOUND).into(), volume: 1.0, pitch: 1.0, position }, BLOCKS, None);
    }

    pub(super) fn end_slain_drops(&mut self, level: usize, id: i32, slain: &Slain, at: [f64; 3]) {
        let player = self.culprit_of(level, slain.player);
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        let dropped = slain.drop(&mut entity.random, player.as_ref());
        self.drop_new_item(level, dropped, at);
    }
}
