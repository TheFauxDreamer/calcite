//! Mods' content that lives inside the server: the parts of a content mod that change the game's own systems, such as
//! its mobs, biomes and structures. A build without the mod skips all of it.

pub mod aether;
pub mod aircraft;
pub mod backpacks;
pub mod conditions;
pub mod friendsandfoes;
mod gson;
pub mod recipe_sync;

/// The payload channels the built-in mods receive on, in the order they register them.
pub fn channels() -> Vec<String> {
    let mut channels = Vec::new();
    if aether::present() {
        channels.extend(aether::CHANNELS.map(str::to_owned));
    }
    if aircraft::present() {
        channels.extend(aircraft::messages::SERVERBOUND.map(str::to_owned));
    }
    channels
}
