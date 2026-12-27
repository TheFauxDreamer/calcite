//! Players using an aircraft: boarding, throwing the pilot out, repairs and the inventory.

use calcite_nbt::Tag;
use calcite_random::RandomSource;

use crate::game::entities::aircraft;
use crate::game::entities::mob::{Held, Interacted, Swing};
use crate::game::mounting::Mount;
use crate::game::play::{Aboard, AircraftScreen, Scores};
use crate::game::sounds::{NEUTRAL, SoundEvent};
use crate::game::text::Text;
use crate::game::{Game, Listener, SystemChat};
use crate::messages::ConnectionId;
use crate::modded::aircraft::config::config;
use crate::modded::aircraft::data::Posture;

const REPAIR_SOUND: &str = "immersive_aircraft:repair";
const REPAIR: &str = "immersive_aircraft.repair";
const INVALID_DIMENSION: &str = "immersive_aircraft.invalid_dimension";
const BROKEN: f64 = 0.33;
const DAMAGED: f64 = 0.66;
const REPAIR_PITCH: f32 = 0.7;
const REPAIR_PITCH_RANGE: f32 = 0.2;

fn consumed() -> Interacted {
    Interacted { swing: Some(Swing::Silent), held: Held::Kept, effects: Vec::new() }
}

impl Game {
    /// What the player's own rules need to know of the aircraft they ride, if any.
    pub(in crate::game) fn note_aboard(&mut self, origin: ConnectionId) {
        let Some(player) = self.player(origin) else {
            return;
        };
        let store = &self.entities[player.level_index()];
        let aboard = player.vehicle().filter(|_| crate::modded::aircraft::present()).and_then(|vehicle| {
            store.get(store.root_vehicle(vehicle)).and_then(aircraft::state)?;
            let direct = store.get(vehicle).filter(|carrier| aircraft::state(carrier).is_some());
            Some(Aboard { crouched: direct.map(|carrier| aircraft::posture(carrier, player.entity_id()) == Some(Posture::Crouching)) })
        });
        if let Some(player) = self.player_mut(origin) {
            player.set_aboard(aboard);
        }
    }

    pub(super) fn overlay(&mut self, origin: ConnectionId, message: Text) {
        self.send_system_chat(origin, &SystemChat::new(&message.into_tag(), true));
    }

    pub(in crate::game) fn interact_with_aircraft(&mut self, origin: ConnectionId, level: usize, id: i32) -> Interacted {
        let (Some(player), Some(entity)) = (self.player(origin), self.entities[level].get(id)) else {
            return Interacted::pass();
        };
        let (secondary, rider) = (player.shift_key_down(), player.entity_id());
        let store = &self.entities[level];
        let together = player.vehicle().is_some_and(|vehicle| store.root_vehicle(vehicle) == store.root_vehicle(id));
        let health = aircraft::health(&entity.data);
        let aboard = entity.passengers.contains(&rider);
        if health >= 1.0 {
            if secondary && !together {
                match aircraft::passenger_in(entity, 0).copied() {
                    Some(pilot) => match self.entities[level].player_connection(pilot.id) {
                        Some(connection) => self.stop_player_riding(connection),
                        None => self.dismount_entity(level, pilot.id, id),
                    },
                    None => self.open_aircraft(origin, level, id),
                }
                return consumed();
            }
            if aircraft::capacity(entity) == 0 {
                self.open_aircraft(origin, level, id);
            }
        }
        if health < 1.0 && (secondary || !config().shift_to_repair) && !aboard {
            self.repair_aircraft(origin, level, id);
            return consumed();
        }
        if !config().valid_dimension(&self.shared.world.levels[level].name) {
            self.overlay(origin, Text::translatable(INVALID_DIMENSION, Vec::new()));
            return Interacted::pass();
        }
        if secondary || !self.start_player_riding(origin, id, Mount::Use) {
            return Interacted::pass();
        }
        consumed()
    }

    fn repair_aircraft(&mut self, origin: ConnectionId, level: usize, id: i32) {
        if let Some(player) = self.player_mut(origin) {
            player.exhaust(config().repair_exhaustion);
        }
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        aircraft::repair(entity, config().repair_speed);
        let health = aircraft::health(&entity.data);
        let position = entity.body.position;
        let pitch = REPAIR_PITCH + entity.random.next_float() * REPAIR_PITCH_RANGE;
        let color = if f64::from(health) < BROKEN {
            "red"
        } else if f64::from(health) < DAMAGED {
            "gold"
        } else {
            "green"
        };
        self.overlay(origin, Text::translatable(REPAIR, vec![Tag::Int((health * 100.0) as i32)]).color(color));
        self.play_sound(level, &SoundEvent { name: REPAIR_SOUND, source: NEUTRAL }, position, 1.0, pitch);
    }

    /// `openInventory`.
    pub(super) fn open_aircraft(&mut self, origin: ConnectionId, level: usize, id: i32) {
        self.lend_chest_vehicle(level, id);
        let Some(entity) = self.entities[level].get(id) else {
            return;
        };
        let Some(size) = aircraft::state(entity).map(|aircraft| aircraft.cargo.items.len()) else {
            return;
        };
        let screen = AircraftScreen { id, vehicle: entity.kind, size };
        let mut others = Vec::new();
        let mut followups = Vec::new();
        if let Some(peer) = self.peers.get_mut(&origin)
            && let Listener::Play(player) = &mut peer.listener
        {
            let mut scores = Scores { board: &mut self.scoreboard, to_others: &mut others };
            player.open_aircraft(&screen, &peer.commands, &mut self.shared, &mut scores, &mut followups);
        }
        self.broadcast_from(origin, &others);
        for followup in followups {
            self.follow_up(origin, followup);
        }
    }
}
