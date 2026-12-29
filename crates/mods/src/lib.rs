//! The mods compiled into this build. To add one, put its crate under `mods/`, add it to this crate's dependencies and
//! list it below by id, with the entrypoint its original starts from.
//!
//! A server owner turns a listed mod off in `config/calcite-mods.toml` with `disabled = ["<id>"]`. The examples
//! (`welcome`, `claims`) load only when asked for, with `enabled = ["<id>"]` there or in `CALCITE_MODS`.

use calcite_mod_api::host::Loaded;
use calcite_mod_api::load;

/// Makes a mod ready: runs its `init`. Only called for mods that are turned on.
pub type Constructor = fn() -> Box<dyn Loaded>;

/// Which of Fabric Loader's entrypoints the original mod starts from. Fabric runs every mod's `main` entrypoint, then
/// every mod's `server` one, so a `server` mod registers its commands and listeners after all `main` mods.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Entrypoint {
    Main,
    Server,
}

/// The mods in this build, by id, each with its original's entrypoint. Calcite's own mods count as `main`.
fn listed() -> Vec<(&'static str, Entrypoint, Constructor)> {
    use Entrypoint::{Main, Server};
    vec![
        ("chunky", Main, || load(calcite_mod_chunky::Chunky::default())),
        ("claims", Main, || load(calcite_mod_claims::Claims::default())),
        ("clumps", Main, || load(calcite_mod_clumps::Clumps)),
        ("copper_rails", Main, || load(calcite_mod_copper_rails::CopperRails::default())),
        ("distanthorizons", Server, || load(calcite_mod_distant_horizons::DistantHorizons::default())),
        ("homes", Main, || load(calcite_mod_homes::Homes::from_file())),
        ("nochatreports", Main, || load(calcite_mod_no_chat_reports::NoChatReports::from_file())),
        ("passiveshield", Main, || load(calcite_mod_passive_shield::PassiveShield::default())),
        ("playertimelimit", Main, || load(calcite_mod_players_time_limit::PlayersTimeLimit::from_file())),
        ("shulkerboxtooltip", Main, || load(calcite_mod_shulker_box_tooltip::ShulkerBoxTooltip::default())),
        ("voicechat", Main, || load(calcite_mod_voice_chat::VoiceChat::default())),
        ("welcome", Main, || load(calcite_mod_welcome::Welcome::default())),
        ("xaerolib", Server, || load(calcite_mod_xaero::XaeroLib::default())),
        ("xaerominimap", Server, || load(calcite_mod_xaero::MapMod::minimap())),
        ("xaeroworldmap", Server, || load(calcite_mod_xaero::MapMod::world_map())),
    ]
}

/// The example mods, which show what the API does and load only when asked for: they would change a server that
/// moved from Fabric.
pub const EXAMPLES: [&str; 2] = ["claims", "welcome"];

/// The mods in the order their events run: the `main` ones, then the `server` ones, each by id, as Fabric Loader sorts
/// the mods it resolves before it runs their entrypoints, so commands and listeners register in the order they do on
/// Fabric.
pub fn all() -> Vec<(&'static str, Constructor)> {
    let mut mods = listed();
    mods.sort_by_key(|(_, entrypoint, _)| *entrypoint);
    mods.into_iter().map(|(id, _, construct)| (id, construct)).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn mods_are_listed_by_id() {
        let ids: Vec<&str> = super::listed().into_iter().map(|(id, _, _)| id).collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        assert_eq!(ids, sorted);
    }

    #[test]
    fn server_entrypoints_run_after_main_ones() {
        let ids: Vec<&str> = super::all().into_iter().map(|(id, _)| id).collect();
        let distant_horizons = ids.iter().position(|id| *id == "distanthorizons");
        let voice_chat = ids.iter().position(|id| *id == "voicechat");
        assert!(voice_chat < distant_horizons);
        assert_eq!(ids.last(), Some(&"xaeroworldmap"));
    }
}
