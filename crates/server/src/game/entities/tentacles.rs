//! Friends & Foes' barnacle tentacle, as the game applies it after the barnacle's tick: what it holds is pulled,
//! squeezed, and let go.

use calcite_data::damage_type_ids::MOB_ATTACK;

use super::Member;
use super::mob::friendsandfoes::barnacle::Tentacle;
use crate::game::Game;
use crate::game::play::DamageSource;

impl Game {
    pub(in crate::game) fn tentacle(&mut self, level: usize, barnacle: i32, tentacle: Tentacle) {
        match tentacle {
            Tentacle::Pull { held, motion } => self.tentacle_pull(level, held, motion),
            Tentacle::Squeeze { held, amount, from } => self.tentacle_squeeze(level, (barnacle, held), (amount, from)),
            Tentacle::Release { boat } => {
                if let Some(state) = self.entities[level].get_mut(boat).and_then(super::boat::state_mut) {
                    state.tentacle_pull = None;
                }
            }
        }
    }

    /// `pull`: `setDeltaMovement` and `syncVelocity`, so those who see it, the held player among them, are told; a
    /// boat (`BoatEntityAccess.setTentaclePull`) keeps it for the end of its own tick.
    fn tentacle_pull(&mut self, level: usize, held: i32, motion: [f64; 3]) {
        if let Some(connection) = self.entities[level].player_connection(held) {
            if let Some(player) = self.player_mut(connection) {
                player.set_motion(motion);
                player.sync_velocity();
            }
            return;
        }
        let Some(entity) = self.entities[level].get_mut(held) else {
            return;
        };
        if let Some(boat) = super::boat::state_mut(entity) {
            boat.tentacle_pull = Some(motion);
            return;
        }
        entity.body.delta = motion;
        entity.sync_velocity = true;
    }

    /// The drag's squeeze: `hurtServer(mobAttack(barnacle), amount)`, without the extras of a mob's own attack.
    fn tentacle_squeeze(&mut self, level: usize, (barnacle, held): (i32, i32), (amount, from): (f32, [f64; 3])) {
        let Some(mut culprit) = self.mob_culprit(level, barnacle) else {
            return;
        };
        culprit.position = from;
        let source = DamageSource {
            kind: MOB_ATTACK.get(),
            causing: Some(culprit.clone()),
            direct: Some(culprit),
            position: None,
            projectile_motion: None,
            burning_arrow: None,
        };
        let member = self.entities[level].player_connection(held).map_or(Member::Entity(held), Member::Player);
        self.hurt_member(level, member, &source, amount);
    }
}
