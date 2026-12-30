//! BCLib's `EntityChair`: the invisible seat in a chair, a bar stool or a taburet, there from the moment the block is
//! placed. A player sits on it by using the block or the seat itself, and a mob that walks into it takes it.

use calcite_data::{BetterEndBlock, BlockState, UseRule, entity_is, entity_type_id};
use calcite_protocol::play::{EntityValue, UseItemOnRequest};

use super::create_entity;
use super::data::{INVISIBLE_FLAG, NO_GRAVITY, SILENT};
use super::entity::{Behavior, Entity};
use super::mob::{Held, Interacted, Swing};
use super::pushing::Pushee;
use super::tick::Effect;
use crate::game::command_blocks::y_rot;
use crate::game::mounting::Mount;
use crate::game::play::Used;
use crate::game::Game;
use crate::log;
use crate::messages::ConnectionId;
use crate::physics::Aabb;
use crate::world::Level;
use crate::world::blocks::Pos;
use crate::world::interaction::facing;
use crate::world::modded::betterend::{chair_seat, is_chair_block};

pub const CHAIR: &str = "bclib:chair";
const WATER_ANIMAL: &str = "WaterAnimal";
const SEARCH_GROWTH: f32 = 0.7;
const SEARCH_SHRINK: f32 = -0.01;

pub fn is_chair(entity: &Entity) -> bool {
    matches!(entity.behavior, Behavior::Chair)
}

pub fn tick(entity: &mut Entity, level: &Level, effects: &mut Vec<Effect>) {
    if is_chair_block(level.block(entity.body.block_position())) {
        entity.base_tick(level, effects);
        return;
    }
    log::info("Chair Block was deleted -> ejecting");
    effects.extend([Effect::Eject, Effect::Discard]);
}

/// Whether the block used has a seat (`useWithoutItem`), in whichever half of a chair was clicked.
pub fn seat_block(level: &Level, pos: Pos) -> Option<(Pos, BlockState)> {
    let state = level.block(pos);
    let UseRule::BetterEnd(class @ (BetterEndBlock::AbstractChair | BetterEndBlock::BaseChair)) = state.block().use_rule() else {
        return None;
    };
    let top = class == BetterEndBlock::BaseChair && crate::world::interaction::is_true(state, "top");
    let pos = if top { [pos[0], pos[1] - 1, pos[2]] } else { pos };
    let state = level.block(pos);
    // The mod reads the facing of whatever is below a lone top half, and fails there.
    is_chair_block(state).then_some((pos, state))
}

fn yaw(state: BlockState) -> f32 {
    facing(state).map_or(0.0, |facing| y_rot(facing.opposite()))
}

impl Game {
    /// `AbstractChair.getEntity`.
    fn chair_at(&self, level: usize, pos: Pos) -> Option<&Entity> {
        let (store, area) = (&self.entities[level], Aabb::of_block(pos));
        store.search(&area).into_iter().filter_map(|id| store.get(id)).find(|entity| is_chair(entity) && !entity.removed && entity.bounding_box().intersects(&area))
    }

    /// Whether the block a player uses is a chair with nobody on it.
    pub(in crate::game) fn free_chair(&self, level: usize, pos: Pos) -> bool {
        seat_block(&self.shared.world.levels[level], pos).is_some_and(|(pos, _)| self.chair_at(level, pos).is_none_or(|chair| chair.passengers.is_empty()))
    }

    /// `AbstractChair.createEntity`.
    pub(in crate::game) fn create_chair(&mut self, level: usize, pos: Pos, state: BlockState) -> Option<i32> {
        let mut chair = entity_type_id(CHAIR).and_then(|kind| create_entity(kind, self.shared.next_entity_id()))?;
        let [x, y, z] = pos.map(f64::from);
        chair.snap_to([x + 0.5, y + chair_seat(state), z + 0.5]);
        chair.body.rotation = [yaw(state), 0.0];
        chair.data.set(NO_GRAVITY, EntityValue::Bool(true));
        chair.data.set(SILENT, EntityValue::Bool(true));
        chair.data.set_flag(INVISIBLE_FLAG, true);
        let id = chair.id;
        self.spawn_entity(level, chair);
        Some(id)
    }

    /// `AbstractChair.useWithoutItem`, once the chair is known to be free.
    pub(in crate::game) fn sit_on_chair(&mut self, id: ConnectionId, request: &UseItemOnRequest, now: u64) {
        let Some((level, held)) = self.player(id).map(|player| (player.level_index(), player.held_in(request.hand))) else {
            return;
        };
        let Some((pos, state)) = seat_block(&self.shared.world.levels[level], request.hit.pos) else {
            return;
        };
        let chair = match self.chair_at(level, pos).map(|chair| chair.id) {
            Some(chair) => Some(chair),
            None => {
                log_creation(pos, state);
                self.create_chair(level, pos, state)
            }
        };
        if let Some(chair) = chair {
            self.start_player_riding(id, chair, Mount::Command);
            if let Some(player) = self.player_mut(id) {
                player.turn_head(yaw(state));
            }
        }
        self.continue_use_item_on(id, request, now, Used::Success { to_self: false }, Some(held).filter(|stack| !stack.is_empty()));
    }

    /// `EntityChair.interact`.
    pub(in crate::game) fn use_chair(&mut self, origin: ConnectionId, id: i32, secondary: bool) -> Interacted {
        if secondary || !self.start_player_riding(origin, id, Mount::Use) {
            return Interacted::pass();
        }
        Interacted { swing: Some(Swing::Silent), held: Held::Kept, effects: Vec::new() }
    }

    /// The end of `EntityChair.localTick`: who stands in the chair takes it, unless a player has it. Nobody is pushed.
    pub(in crate::game) fn seat_on_chair(&mut self, level: usize, id: i32, players: &[Pushee]) {
        let Some(chair) = self.entities[level].get(id).filter(|entity| is_chair(entity) && !entity.removed && entity.passengers.is_empty()) else {
            return;
        };
        let area = chair.bounding_box().inflate([f64::from(SEARCH_GROWTH), f64::from(SEARCH_SHRINK), f64::from(SEARCH_GROWTH)]);
        let found = {
            let crowd = self.crowd(level, players);
            crowd.pushable_by(&crowd.pusher(chair), &area)
        };
        for other in found {
            let store = &self.entities[level];
            let free = store.get(id).is_some_and(|chair| chair.passengers.is_empty());
            let carries_chair = store.get(other.id).is_some_and(|entity| entity.passengers.contains(&id));
            if free && !carries_chair && !other.passenger && other.living && !store.has_player(other.id) && !entity_is(other.kind, WATER_ANIMAL) {
                self.start_riding_entity(level, other.id, id);
            }
        }
    }
}

pub fn log_creation(pos: Pos, state: BlockState) {
    let [x, y, z] = pos;
    log::info(&format!("Creating Chair at BlockPos{{x={x}, y={y}, z={z}}}, {}", crate::world::block_entities::state_name(state)));
}
