//! Sit's seat (`SitEntity`): invisible, in the middle of the block a player sits on, and gone when they stand up.

use calcite_data::Direction;
use calcite_physics::SupportType;
use calcite_worldgen::feature::LevelReader;

use super::dismount::{Alighting, Dismounted};
use super::entity::{Behavior, Entity};
use super::tick::Effect;
use super::create_entity;
use crate::game::Game;
use crate::game::mounting::Mount;
use crate::messages::ConnectionId;
use crate::modded::sit::SEAT;
use crate::world::blocks::Pos;
use crate::world::{Level, World};

pub fn is_seat(entity: &Entity) -> bool {
    matches!(entity.behavior, Behavior::Seat)
}

/// A seat with nobody on it goes, which the mod leaves standing: a player who teleports or dies would block it.
pub fn tick(entity: &mut Entity, level: &Level, effects: &mut Vec<Effect>) {
    entity.base_tick(level, effects);
    if entity.passengers.is_empty() {
        effects.push(Effect::Discard);
    }
}

/// `getDismountLocationForPassenger`: back to where the player was, one block higher without a solid floor there.
pub fn dismount_location<P>(world: &World, level: usize, vehicle: &Entity, rider: &Alighting<P>) -> Option<Dismounted<P>> {
    let [x, y, z] = world.seats.before(level, vehicle.id).filter(|_| rider.player)?;
    let below = [x, y - 1.0, z].map(|axis| axis.floor() as i32);
    let level = &world.levels[level];
    let floor = level.face_sturdy(level.block(below), below, Direction::Up, SupportType::Full);
    Some(Dismounted { position: [x, if floor { y } else { y + 1.0 }, z], pose: None })
}

impl Game {
    /// `SitHandler.onRightClickBlock`, once the block and the player allow it.
    pub(in crate::game) fn sit_down(&mut self, level: usize, id: ConnectionId, pos: Pos) {
        let Some(before) = self.player(id).map(|player| player.position()) else {
            return;
        };
        let Some(mut seat) = calcite_data::entity_type_id(SEAT).and_then(|kind| create_entity(kind, self.shared.next_entity_id())) else {
            return;
        };
        seat.body.set_position(pos.map(|axis| f64::from(axis) + 0.5));
        seat.no_physics = true;
        let vehicle = seat.id;
        self.shared.world.seats.take(level, pos, vehicle, before);
        self.spawn_entity(level, seat);
        self.start_player_riding(id, vehicle, Mount::Use);
    }

    /// Removes a seat its player has left.
    pub(in crate::game) fn clear_seat(&mut self, level: usize, vehicle: i32) {
        if self.entities[level].get(vehicle).is_some_and(|entity| is_seat(entity) && !entity.removed && entity.passengers.is_empty()) {
            self.discard_entity(level, vehicle);
        }
    }

    /// `SitEntity.remove` frees the seat's block, even when a newer seat has it: that of a player who sat on the block
    /// again after coming back seated.
    pub(super) fn free_seat(&mut self, level: usize, id: i32) {
        let Some(pos) = self.entities[level].get(id).filter(|entity| is_seat(entity)).map(|entity| entity.body.block_position()) else {
            return;
        };
        self.shared.world.seats.free(level, pos);
    }

    /// `SitHandler.onBreak`: the block is freed first, so its player gets up from the seat, not back to where they were.
    pub(in crate::game) fn seat_broken(&mut self, level: usize, pos: Pos) {
        if let Some(seat) = self.shared.world.seats.free(level, pos) {
            self.eject_passengers(level, seat);
        }
    }
}
