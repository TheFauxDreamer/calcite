//! The Cloud Staff's minions: calling them to a player, sending them away and having them shoot (`CloudStaffItem`).

use super::Game;
use super::entities::mob::aether::cloud_minion::{self, MinionShot, Owner};
use super::entities::mob::aether::{Aether, aether, aether_mut};
use super::entities::projectile::{aim, shoot, with_source_movement};
use super::entities::{Behavior, create_entity};
use super::play::PlayListener;
use crate::messages::ConnectionId;
use crate::modded::aether::player::payload;

const CLOUD_CRYSTAL: &str = "aether:cloud_crystal";

/// What a player's Cloud Staff has their minions do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MinionOrder {
    Come,
    Go,
    Shoot,
}

fn owner(player: &PlayListener) -> Owner {
    Owner {
        uuid: player.uuid(),
        id: player.entity_id(),
        position: player.position(),
        rotation: player.rotation(),
        head: player.head_rotation(),
        alive: player.is_alive(),
    }
}

impl Game {
    pub(super) fn order_minions(&mut self, level: usize, connection: ConnectionId, order: MinionOrder) {
        if order == MinionOrder::Come {
            self.call_minions(level, connection);
            return;
        }
        let minions = self.player(connection).and_then(PlayListener::aether).map(|aether| aether.minions.clone()).unwrap_or_default();
        for id in minions {
            let Some(entity) = self.entities[level].unmoved_mut(id) else {
                continue;
            };
            match order {
                MinionOrder::Go => cloud_minion::dismiss(&mut entity.data),
                _ => {
                    if let Some(Aether::CloudMinion(minion)) = aether_mut(entity) {
                        minion.should_shoot = true;
                    }
                }
            }
        }
    }

    fn call_minions(&mut self, level: usize, connection: ConnectionId) {
        let (Some(owner), Some(kind)) = (self.player(connection).map(owner), calcite_data::entity_type_id(cloud_minion::CLOUD_MINION)) else {
            return;
        };
        let ids = [true, false].map(|right| {
            let id = self.shared.next_entity_id();
            let mut minion = create_entity(kind, id).expect("cloud minions are ported");
            cloud_minion::call(&mut minion, owner, right);
            (id, minion)
        });
        let [(right, first), (left, second)] = ids;
        self.spawn_entity(level, first);
        self.spawn_entity(level, second);
        if let Some(aether) = self.player_mut(connection).and_then(PlayListener::aether_mut) {
            aether.minions = vec![right, left];
        }
        let bytes = [owner.id, right, left].map(i32::to_be_bytes).concat();
        self.send_aether(connection, payload("aether:add_cloud_minions", &bytes));
    }

    /// `checkToRemoveCloudMinions`.
    pub(super) fn check_cloud_minions(&mut self, connection: ConnectionId) {
        let Some(minions) = self.player(connection).and_then(PlayListener::aether).map(|aether| &aether.minions).filter(|minions| !minions.is_empty()) else {
            return;
        };
        let left: Vec<i32> = minions.iter().copied().filter(|&id| self.entities.iter().any(|store| store.get(id).is_some_and(|entity| !entity.removed))).collect();
        if let Some(aether) = self.player_mut(connection).and_then(PlayListener::aether_mut) {
            aether.minions = left;
        }
    }

    /// Tells a minion of the player it follows, before its turn.
    pub(super) fn begin_minion_tick(&mut self, level: usize, id: i32) {
        let store = &self.entities[level];
        let Some(entity) = store.get(id).filter(|entity| matches!(aether(entity), Some(Aether::CloudMinion(_)))) else {
            return;
        };
        let found = store.player_connection(cloud_minion::owner_id(&entity.data)).and_then(|connection| self.player(connection)).map(owner);
        if let Some(Aether::CloudMinion(minion)) = self.entities[level].unmoved_mut(id).and_then(aether_mut) {
            minion.owner = found;
        }
    }

    pub(super) fn minion_shoots(&mut self, level: usize, shot: &MinionShot) {
        let Some(mut crystal) = calcite_data::entity_type_id(CLOUD_CRYSTAL).and_then(|kind| create_entity(kind, self.shared.next_entity_id())) else {
            return;
        };
        crystal.body.set_position(shot.position);
        let [y_rot, x_rot] = shot.rotation;
        shoot(&mut crystal, aim(x_rot, y_rot, 0.0), 1.0, 1.0);
        crystal.body.delta = with_source_movement(crystal.body.delta, shot.movement, shot.on_ground);
        if let Behavior::Projectile(projectile) = &mut crystal.behavior {
            projectile.owner = Some(shot.owner.uuid);
            projectile.owner_id = Some(shot.owner.id);
        }
        self.spawn_entity(level, crystal);
    }
}
