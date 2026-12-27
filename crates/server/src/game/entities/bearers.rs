//! Players who carry an entity, which nothing in vanilla does: The Aether's aerbunnies ride on their heads.

use super::Entities;

impl Entities {
    /// The entities riding a player.
    pub fn borne_by(&self, player: i32) -> &[i32] {
        self.bearers.get(&player).map_or(&[], Vec::as_slice)
    }

    /// `startRiding` a player, once it may.
    pub fn bear(&mut self, rider: i32, player: i32) {
        if let Some(entity) = self.get_mut(rider) {
            entity.data.set_standing();
            entity.vehicle = Some(player);
            self.bearers.entry(player).or_default().push(rider);
        }
    }

    pub(super) fn unburden(&mut self, player: i32, rider: i32) {
        if let Some(borne) = self.bearers.get_mut(&player) {
            borne.retain(|each| *each != rider);
            if borne.is_empty() {
                self.bearers.remove(&player);
            }
        }
    }

    pub(super) fn unburden_all(&mut self, rider: i32) {
        self.bearers.retain(|_, borne| {
            borne.retain(|each| *each != rider);
            !borne.is_empty()
        });
    }
}
