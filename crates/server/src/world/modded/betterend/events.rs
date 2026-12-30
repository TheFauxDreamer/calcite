//! What Better End's blocks ask of the players around them and of other levels.

use super::super::super::Level;
use super::super::super::blocks::Pos;
use super::super::super::interaction::Effect;

pub enum EndEvent {
    /// `ServerLevel.sendParticles` of a particle with options of its own.
    Particles { particle: Vec<u8>, position: [f64; 3], spread: [f32; 3], speed: f32, count: i32 },
    /// `playSound` for everyone, from a neutral source.
    Sound { name: &'static str, pos: Pos, volume: f32 },
    /// An infusion pedestal here finished its ritual.
    Infused(Pos),
    /// `RitualUpdate`, for everyone in the level.
    Ritual { center: Pos, axis: usize, active: bool, will_activate: bool },
    /// This player lit an eternal portal.
    PortalOn(u128),
    /// An active frame block went away.
    FrameBroken(Pos),
}

impl Level {
    pub(in crate::world) fn end_event(&mut self, event: EndEvent) {
        self.queue_effect(Effect::BetterEnd(Box::new(event)));
    }
}
