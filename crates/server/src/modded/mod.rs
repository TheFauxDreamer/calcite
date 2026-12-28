//! Mods' content that lives inside the server: the parts of a content mod that change the game's own systems, such as
//! its mobs, biomes and structures. A build without the mod skips all of it.

pub mod aether;
pub mod aircraft;
pub mod backpacks;
pub mod conditions;
pub mod friendsandfoes;
mod gson;
pub mod recipe_sync;
pub mod sit;
pub mod synced_config;

/// The payload channels the built-in mods receive on, in the order they register them.
pub fn channels() -> Vec<String> {
    let (own, library) = aether::CHANNELS.split_at(aether::OWN_CHANNELS);
    let mut channels: Vec<&str> = Vec::new();
    if aether::present() {
        channels.extend(own);
    }
    if aircraft::present() {
        channels.extend(aircraft::messages::SERVERBOUND);
    }
    if aether::present() {
        channels.extend(library);
    }
    channels.into_iter().map(str::to_owned).collect()
}
