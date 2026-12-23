//! Friends & Foes' totems of freezing and illusion, beyond the player who used one (`TotemUtil`).

use calcite_data::effect_ids::{BLINDNESS, SLOWNESS};

use super::Game;
use super::entities::{Member, mob};
use super::play::{EffectInstance, FnfPursued, FnfTotem};
use crate::messages::ConnectionId;

/// `freezeEntities`: everyone living within nine blocks but its user and creative players is frozen and slowed for
/// 20 seconds.
const FREEZE_REACH: f64 = 9.0;
const FROZEN_TICKS: i32 = 400;
const SLOWNESS_AMPLIFIER: i32 = 1;
/// `createIllusions`: those after the player within 18 blocks are blinded for 20 seconds.
const PURSUER_REACH: f64 = 18.0;
const PURSUER_BLINDNESS: i32 = 400;
const PURSUER_BLINDNESS_AMPLIFIER: i32 = 1;

impl Game {
    pub(super) fn fnf_totem(&mut self, level: usize, user: ConnectionId, totem: FnfTotem) {
        let Some(user_id) = self.player(user).map(|player| player.entity_id()) else {
            return;
        };
        let chunk = ((totem.position[0].floor() as i32) >> 4, (totem.position[2].floor() as i32) >> 4);
        let packet = super::play::totem_packet(totem.item, user_id);
        let watchers: Vec<ConnectionId> =
            self.in_game().filter(|(other, player)| *other != user && player.level_index() == level && player.tracks_chunk(chunk)).map(|(other, _)| other).collect();
        for watcher in watchers {
            super::send(&self.peers[&watcher].commands, packet.clone());
        }
        if !totem.illusion {
            self.freeze_around(level, user_id, &totem);
        }
    }

    /// The mobs `createIllusions` would find after the player, gathered before a blow while a totem of illusion is in
    /// hand: within 18 blocks, alive, their target the player.
    pub(super) fn fnf_pursuers(&self, connection: ConnectionId) -> Vec<i32> {
        let Some(player) = self.player(connection).filter(|player| player.holds_fnf_illusion_totem()) else {
            return Vec::new();
        };
        let (level, user) = (player.level_index(), player.entity_id());
        let area = player.bounding_box(&self.shared).inflate([PURSUER_REACH; 3]);
        let store = &self.entities[level];
        store
            .search(&area)
            .into_iter()
            .filter(|&id| {
                store.get(id).is_some_and(|entity| {
                    mob::state(entity).is_some_and(|mob| mob.target == Some(user)) && mob::health(&entity.data) > 0.0 && entity.bounding_box().intersects(&area)
                })
            })
            .collect()
    }

    /// The rest of `createIllusions`, for the mobs that were after the player: set on the copies, and blinded.
    pub(super) fn fnf_pursued(&mut self, level: usize, user: ConnectionId, pursued: Vec<FnfPursued>) {
        let Some(user_id) = self.player(user).map(|player| player.entity_id()) else {
            return;
        };
        for FnfPursued { pursuer, on_illusions } in pursued {
            if let Some((hurt_by, hurt)) = on_illusions
                && let Some(entity) = self.entities[level].get_mut(pursuer)
            {
                mob::friendsandfoes::player_illusion::set_on_illusions(entity, hurt_by, hurt);
            }
            self.afflict(level, user_id, pursuer, EffectInstance::new(BLINDNESS, PURSUER_BLINDNESS, PURSUER_BLINDNESS_AMPLIFIER, false, true));
        }
    }

    fn freeze_around(&mut self, level: usize, user: i32, totem: &FnfTotem) {
        let area = totem.area.inflate([FREEZE_REACH; 3]);
        for member in self.entities[level].members_near(&area) {
            match member {
                Member::Player(connection) => {
                    let frozen = self.player(connection).is_some_and(|player| {
                        player.entity_id() != user && player.is_alive() && !player.is_spectator() && !player.is_creative() && player.bounding_box(&self.shared).intersects(&area)
                    });
                    if frozen {
                        self.player_suffers(connection, |player, arena| {
                            player.set_ticks_frozen(FROZEN_TICKS);
                            player.add_effect(EffectInstance::new(SLOWNESS, FROZEN_TICKS, SLOWNESS_AMPLIFIER, false, true), arena);
                        });
                    }
                }
                Member::Entity(id) => {
                    let frozen = self.entities[level]
                        .get(id)
                        .is_some_and(|entity| mob::state(entity).is_some() && mob::health(&entity.data) > 0.0 && entity.bounding_box().intersects(&area));
                    if frozen {
                        self.set_entity_frozen(level, id, FROZEN_TICKS);
                        self.afflict(level, user, id, EffectInstance::new(SLOWNESS, FROZEN_TICKS, SLOWNESS_AMPLIFIER, false, true));
                    }
                }
            }
        }
    }
}
