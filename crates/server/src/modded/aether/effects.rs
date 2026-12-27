//! The Aether's two effects: Inebriation, which makes one stagger, and Remedy, which ends it.

use std::sync::{LazyLock, Mutex, PoisonError};

use calcite_data::{EffectKind, mob_effects};
use calcite_random::RandomSource;

use crate::world::Level;

const INEBRIATION_DAMAGE: &str = "aether:inebriation";
const DAMAGE_INTERVAL: i32 = 50;
const PURPLE_DYE: &str = "minecraft:purple_dye";
const HEAD: f64 = 0.8;

/// `InebriationEffect` keeps where it leads to once for all who have it: the push, then the turn.
static LEADS: Mutex<[f64; 2]> = Mutex::new([0.0; 2]);

/// The damage type that Inebriation deals.
pub static DAMAGE: LazyLock<Option<usize>> = LazyLock::new(|| calcite_data::damage_type_id(INEBRIATION_DAMAGE));

pub fn hurts(tick_count: i32) -> bool {
    tick_count % DAMAGE_INTERVAL == 0
}

/// `InebriationEffect.distractEntity`: how far one is pushed along both axes, and turned both ways, this tick.
pub fn distraction(level: &Level) -> (f64, f64) {
    let gaussian = level.random.draw_shared(|random| random.next_gaussian());
    let mut leads = LEADS.lock().unwrap_or_else(PoisonError::into_inner);
    let [push, turn] = *leads;
    *leads = [0.2 * (0.1 * gaussian) + 0.8 * push, 0.125 * (std::f64::consts::FRAC_PI_4 * gaussian) + (1.0 - 0.125) * turn];
    (leads[0], leads[1])
}

/// Turned by so much, as `setYRot` and `setXRot` of a sum round.
pub fn turned(rotation: [f32; 2], turn: f64) -> [f32; 2] {
    rotation.map(|angle| (f64::from(angle) + turn) as f32)
}

/// The dye about a staggering head: the item, and where.
pub fn dye([x, y, z]: [f64; 3], height: f32) -> Option<(u32, [f64; 3])> {
    Some((calcite_data::entry_id("minecraft:item", PURPLE_DYE)?, [x, y + f64::from(height) * HEAD, z]))
}

pub fn is_inebriation(effect: usize) -> bool {
    mob_effects()[effect].kind == EffectKind::Inebriation
}

pub fn inebriation() -> Option<usize> {
    static ID: LazyLock<Option<usize>> = LazyLock::new(|| mob_effects().iter().position(|effect| effect.kind == EffectKind::Inebriation));
    *ID
}

pub fn remedy() -> Option<usize> {
    static ID: LazyLock<Option<usize>> = LazyLock::new(|| mob_effects().iter().position(|effect| effect.kind == EffectKind::Remedy));
    *ID
}
