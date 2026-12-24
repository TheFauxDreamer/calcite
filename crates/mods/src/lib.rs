//! The mods compiled into this build. To add one, put its crate under `mods/`, add it to this crate's dependencies and
//! list it below with its id, in order.
//!
//! A server owner turns a listed mod off in `config/calcite-mods.toml` with `disabled = ["<id>"]`.

use calcite_mod_api::host::Loaded;
use calcite_mod_api::load;

/// Makes a mod ready: runs its `init`. Only called for mods that are turned on.
pub type Constructor = fn() -> Box<dyn Loaded>;

/// The mods in this build, by id. Their events run in this order: by id, as Fabric Loader sorts the mods it resolves
/// before it runs their entrypoints, so commands and listeners register in the order they do on Fabric.
pub fn all() -> Vec<(&'static str, Constructor)> {
    vec![
        ("chunky", || load(calcite_mod_chunky::Chunky::default())),
        ("claims", || load(calcite_mod_claims::Claims::default())),
        ("clumps", || load(calcite_mod_clumps::Clumps)),
        ("copper_rails", || load(calcite_mod_copper_rails::CopperRails::default())),
        ("distanthorizons", || load(calcite_mod_distant_horizons::DistantHorizons::default())),
        ("homes", || load(calcite_mod_homes::Homes::default())),
        ("nochatreports", || load(calcite_mod_no_chat_reports::NoChatReports::from_file())),
        ("shulkerboxtooltip", || load(calcite_mod_shulker_box_tooltip::ShulkerBoxTooltip::default())),
        ("voicechat", || load(calcite_mod_voice_chat::VoiceChat::default())),
        ("welcome", || load(calcite_mod_welcome::Welcome::default())),
        ("xaerolib", || load(calcite_mod_xaero::XaeroLib::default())),
        ("xaerominimap", || load(calcite_mod_xaero::MapMod::minimap())),
        ("xaeroworldmap", || load(calcite_mod_xaero::MapMod::world_map())),
    ]
}

#[cfg(test)]
mod tests {
    #[test]
    fn mods_are_listed_by_id() {
        let ids: Vec<&str> = super::all().into_iter().map(|(id, _)| id).collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        assert_eq!(ids, sorted);
    }
}
