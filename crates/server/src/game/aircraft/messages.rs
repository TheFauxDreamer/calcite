//! What the mod's clients ask for, each on its own channel.

use calcite_data::damage_type_ids::FALL;
use calcite_nbt::Tag;

use crate::game::{Game, send};
use crate::game::entities::aircraft;
use crate::game::play::DamageSource;
use crate::game::text::Text;
use crate::messages::{ConnectionId, internal_exception};
use crate::modded::aircraft::config::config;
use crate::modded::aircraft::data::SlotKind;
use crate::modded::aircraft::messages::{Command, Message, inventory_update, read};

const SEAT_SELECTED: &str = "immersive_aircraft.seat_selected";
const BOOST_TICKS: i32 = 50;

impl Game {
    pub(in crate::game) fn aircraft_message(&mut self, origin: ConnectionId, channel: &str, data: &[u8]) {
        if self.player(origin).is_none() {
            return;
        }
        match read(channel, data) {
            Ok(Some(message)) => self.act_on(origin, &message),
            Ok(None) => {}
            Err(problem) => self.disconnect(origin, internal_exception(&format!("Failed to decode packet '{channel}': {problem:?}"))),
        }
    }

    /// The aircraft the player rides: directly, or at the root of what they ride.
    pub(super) fn aircraft_of(&self, origin: ConnectionId, direct: bool) -> Option<(usize, i32)> {
        let player = self.player(origin)?;
        let level = player.level_index();
        let store = &self.entities[level];
        let vehicle = player.vehicle()?;
        let vehicle = if direct { vehicle } else { store.root_vehicle(vehicle) };
        store.get(vehicle).and_then(aircraft::state).map(|_| (level, vehicle))
    }

    fn flies(&self, origin: ConnectionId, level: usize, id: i32) -> bool {
        let rider = self.player(origin).map(|player| player.entity_id());
        rider.is_some() && self.entities[level].get(id).and_then(aircraft::pilot).map(|pilot| pilot.id) == rider
    }

    fn act_on(&mut self, origin: ConnectionId, message: &Message) {
        match message {
            Message::Collision(damage) => self.aircraft_collided(origin, *damage),
            Message::Command(command, velocity) => self.aircraft_command(origin, *command, *velocity),
            Message::EnginePower(power) => {
                if let Some((level, id)) = self.aircraft_of(origin, true).filter(|(level, id)| self.flies(origin, *level, *id)) {
                    self.update_aircraft_crew(level, id);
                    if let Some(entity) = self.entities[level].get_mut(id) {
                        aircraft::set_engine_target(entity, *power);
                    }
                }
            }
            Message::PilotInput { vehicle, input } => {
                let Some((level, id)) = self.aircraft_of(origin, true).filter(|(level, id)| id == vehicle && self.flies(origin, *level, *id)) else {
                    return;
                };
                let Some(pilot) = self.player(origin).filter(|player| player.is_alive() && input.iter().all(|axis| axis.is_finite())).map(|player| player.profile.id) else {
                    return;
                };
                let game_time = self.shared.world.levels[level].game_time();
                if let Some(entity) = self.entities[level].get_mut(id) {
                    aircraft::receive_input(entity, pilot, *input, game_time);
                }
            }
            Message::Fire { slot, index, direction } => self.fire_aircraft(origin, (*slot, *index), *direction),
            Message::ChangeSeat { vehicle, seat } => {
                if let Some((level, id)) = self.aircraft_of(origin, true).filter(|(_, id)| id == vehicle) {
                    self.change_seat(origin, level, id, *seat);
                }
            }
            Message::Inventory(id) => self.tell_aircraft_slots(origin, *id),
        }
    }

    fn aircraft_collided(&mut self, origin: ConnectionId, damage: f32) {
        let Some((level, id)) = self.aircraft_of(origin, false).filter(|(level, id)| config().collision_damage && self.flies(origin, *level, *id)) else {
            return;
        };
        let damage = damage * config().collision_damage_multiplier;
        let source = DamageSource::of(FALL.get());
        self.hurt_vehicle(level, id, &source, damage);
        if self.entities[level].get(id).is_some_and(|entity| !entity.removed) {
            return;
        }
        let mut hurt = damage * config().crash_damage;
        self.player_suffers(origin, |player, arena| {
            if config().prevent_kill_through_crash {
                hurt = hurt.min(player.health() - 1.0);
            }
            player.hurt(&source, hurt, arena)
        });
    }

    fn aircraft_command(&mut self, origin: ConnectionId, command: Command, velocity: [f64; 3]) {
        let Some((level, id)) = self.aircraft_of(origin, false) else {
            return;
        };
        match command {
            Command::Dismount => {
                let flew = self.flies(origin, level, id);
                self.stop_player_riding(origin);
                if let Some(entity) = self.entities[level].get_mut(id).filter(|_| flew) {
                    aircraft::chill(entity);
                    if velocity.iter().all(|axis| axis.is_finite()) {
                        entity.body.delta = velocity;
                    }
                }
            }
            Command::Inventory => self.open_aircraft(origin, level, id),
            Command::Boost if self.flies(origin, level, id) => self.boost_aircraft(level, id),
            Command::Boost | Command::Damage => {}
        }
    }

    /// Burns a rocket from each booster slot.
    fn boost_aircraft(&mut self, level: usize, id: i32) {
        self.adopt_viewed_cargo(level, id);
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        let slots: Vec<usize> = aircraft::vehicle(entity).slots_of(&SlotKind::Booster).collect();
        let ready = aircraft::boost_left(&entity.data) <= 0;
        let Some(aircraft) = aircraft::state_mut(entity).filter(|_| ready) else {
            return;
        };
        let filled: Vec<usize> = slots.iter().copied().filter(|slot| aircraft.cargo.items.get(*slot).is_some_and(|stack| stack.as_ref().is_some_and(|stack| !stack.is_empty()))).collect();
        if filled.is_empty() {
            return;
        }
        let mut length = 0;
        for slot in slots {
            let held = &mut aircraft.cargo.items[slot];
            length += held.as_ref().and_then(|stack| stack.fireworks()).map_or(1, |fireworks| fireworks.flight_duration);
            if let Some(stack) = held.as_mut() {
                stack.count -= 1;
            }
            held.take_if(|stack| stack.is_empty());
        }
        aircraft::set_boost(&mut entity.data, length * BOOST_TICKS);
        self.share_aircraft_cargo(level, id);
    }

    fn change_seat(&mut self, origin: ConnectionId, level: usize, id: i32, seat: i32) {
        let Some(rider) = self.player(origin).map(|player| player.entity_id()) else {
            return;
        };
        let Some((left, displaced)) = self.entities[level].get_mut(id).and_then(|entity| aircraft::change_seat(entity, rider, seat)) else {
            return;
        };
        let selected = |seat: i32| Text::translatable(SEAT_SELECTED, vec![Tag::Int(seat + 1)]);
        self.overlay(origin, selected(seat));
        if let Some(other) = displaced.filter(|other| other.player).and_then(|other| self.entities[level].player_connection(other.id)) {
            self.overlay(other, selected(left as i32));
        }
    }

    /// `RequestInventory`: every slot up to the last that is not cargo, which the mod leaves out.
    fn tell_aircraft_slots(&mut self, origin: ConnectionId, id: i32) {
        let Some(player) = self.player(origin) else {
            return;
        };
        let level = player.level_index();
        self.adopt_viewed_cargo(level, id);
        let Some((entity, state)) = self.entities[level].get(id).and_then(|entity| Some((entity, aircraft::state(entity)?))) else {
            return;
        };
        let last = aircraft::vehicle(entity).last_sync_index();
        let packets: Vec<Vec<u8>> = state.cargo.items.iter().enumerate().take(last).map(|(slot, stack)| inventory_update(id, slot, stack.as_ref())).collect();
        if let Some(peer) = self.peers.get(&origin) {
            for packet in packets {
                send(&peer.commands, packet);
            }
        }
    }
}
