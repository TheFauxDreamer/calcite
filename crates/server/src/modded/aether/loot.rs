//! What the Aether's loot functions do to the world: `SpawnXP`, `SpawnTNT` and `WhirlwindSpawnEntity`. Rolling loot only
//! reads the level, so they wait here until the level's effects are sent
//! (`game/entities/aether/loot.rs`).

use std::sync::{Arc, Mutex, PoisonError};

use calcite_loot::LootEffect;

#[derive(Clone, Default)]
pub struct Deeds(Arc<Mutex<Vec<([f64; 3], LootEffect)>>>);

impl Deeds {
    pub fn push(&self, origin: [f64; 3], effect: LootEffect) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).push((origin, effect));
    }

    pub fn take(&self) -> Vec<([f64; 3], LootEffect)> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}
