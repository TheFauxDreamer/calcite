use calcite_java::mth::floor;

use super::chunks::{View, view_distance};
use super::{PlayListener, SPECTATOR, WaypointReceiver, WaypointSource};
use crate::messages::ConnectionId;

const BLOCKS_PER_CHUNK: i32 = 16;

#[repr(C)]
pub struct Card {
    pub id: ConnectionId,
    pub level: usize,
    pub position: [f64; 3],
    pub turn: u32,
    pub view: Option<View>,
    pub view_changes: u32,
    pub entity: i32,
    requested_view: i8,
    pub awaits_chunks: bool,
    pub removed: bool,
    pub spectator: bool,
    pub spectating: bool,
    first_tick: bool,
    uuid: u128,
    transmit_range: f64,
    receive_range: f64,
}

impl PlayListener {
    pub fn card(&self, id: ConnectionId) -> Card {
        let ranges = self.attributes.signal_ranges();
        Card {
            id,
            level: self.level,
            position: self.movement.body.position,
            turn: 0,
            view: self.chunks.view(),
            view_changes: self.chunks.changes(),
            entity: self.entity_id,
            requested_view: self.information.view_distance,
            awaits_chunks: self.chunks.awaits_any(),
            removed: self.combat.removed,
            spectator: self.game_mode == SPECTATOR,
            spectating: self.camera.is_some(),
            first_tick: self.in_first_tick(),
            uuid: self.profile.id,
            transmit_range: ranges.transmit,
            receive_range: ranges.receive,
        }
    }
}

impl Card {
    pub fn shares_block(&self, position: [f64; 3]) -> bool {
        self.position.map(floor) == position.map(floor)
    }

    pub fn looks_alike_from_afar(&self, other: &Card) -> bool {
        self.shares_block(other.position)
            && (self.view, self.spectator, self.first_tick, self.uuid) == (other.view, other.spectator, other.first_tick, other.uuid)
            && (self.transmit_range, self.receive_range) == (other.transmit_range, other.receive_range)
    }

    pub fn has_uuid(&self, uuid: u128) -> bool {
        self.uuid == uuid
    }

    pub fn view_blocks(&self, server_view_distance: i32) -> i32 {
        view_distance(self.requested_view, server_view_distance) * BLOCKS_PER_CHUNK
    }

    pub fn covers(&self, chunk: (i32, i32)) -> bool {
        self.view.is_some_and(|view| view.contains(chunk))
    }

    pub fn is_shown_to(&self, watcher: &Card) -> bool {
        !watcher.removed && if watcher.spectator { !self.spectating } else { !self.spectator }
    }

    pub fn waypoint_source(&self) -> WaypointSource {
        WaypointSource {
            uuid: self.uuid,
            position: self.position,
            transmit_range: self.transmit_range,
            spectator: self.spectator,
            first_tick: self.first_tick,
            carried: Vec::new(),
        }
    }

    pub fn waypoint_receiver(&self) -> WaypointReceiver {
        WaypointReceiver { uuid: self.uuid, position: self.position, receive_range: self.receive_range, spectator: self.spectator, view: self.view }
    }
}
