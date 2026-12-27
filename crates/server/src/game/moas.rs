//! What a moa does to the player who boards or feeds it (`Moa.addPassenger` and `MoaInteractPacket`).

use calcite_data::attribute_ids::ATTACK_DAMAGE;

use super::Game;
use super::entities::mob::aether::{Aether, aether, moa};
use super::play::PlayListener;
use crate::messages::ConnectionId;
use crate::modded::aether::player::{Synced, payload};

impl Game {
    /// `Moa.addPassenger`: the moa and the player each remember the other.
    pub(super) fn moa_boarded(&mut self, level: usize, vehicle: i32, rider: ConnectionId) {
        if !self.entities[level].get(vehicle).is_some_and(|entity| matches!(aether(entity), Some(Aether::Moa(_)))) {
            return;
        }
        let Some(uuid) = self.player(rider).map(PlayListener::uuid) else {
            return;
        };
        let Some(entity) = self.entities[level].get_mut(vehicle) else {
            return;
        };
        let moa = moa::own_uuid(&mut entity.data);
        moa::set_last_rider(&mut entity.data, uuid);
        self.with_arena(rider, &mut Vec::new(), |player, arena| player.set_aether_synced("setLastRiddenMoa", Synced::Uuid(Some(moa)), arena));
        self.flush_signals(rider);
    }

    /// What a player's blow leaves with them (`AccessoryHooks.setAttack`), and the attribute that comes to be where
    /// their weapon is weighed.
    pub(super) fn aether_attacked(&mut self, player: u128, weighed: bool) {
        let Some(player) = self.player_by_uuid(player).and_then(|connection| self.player_mut(connection)) else {
            return;
        };
        if weighed {
            player.attributes_mut().ensure(ATTACK_DAMAGE);
        } else if let Some(aether) = player.aether_mut() {
            aether.attacked_with_invisibility = true;
        }
    }

    pub(super) fn moa_fed(&mut self, player: u128, main_hand: bool) {
        let Some(id) = self.player_by_uuid(player).and_then(|connection| self.player(connection)).map(PlayListener::entity_id) else {
            return;
        };
        let packet = payload("aether:interact_with_moa", &[&id.to_be_bytes()[..], &[u8::from(main_hand)]].concat());
        let everyone: Vec<ConnectionId> = self.in_game().map(|(connection, _)| connection).collect();
        for connection in everyone {
            self.send_aether(connection, packet.clone());
        }
    }
}
