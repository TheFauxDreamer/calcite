//! The mods compiled into this build. To add one, put its crate under `mods/`, add it to this crate's dependencies and
//! list it below with its id.
//!
//! A server owner turns a listed mod off in `config/calcite-mods.toml` with `disabled = ["<id>"]`.

use calcite_mod_api::host::Loaded;
use calcite_mod_api::load;

/// Makes a mod ready: runs its `init`. Only called for mods that are turned on.
pub type Constructor = fn() -> Box<dyn Loaded>;

/// The mods in this build, by id. Their events run in this order.
pub fn all() -> Vec<(&'static str, Constructor)> {
    vec![
        ("welcome", || load(calcite_mod_welcome::Welcome::default())),
        ("homes", || load(calcite_mod_homes::Homes::default())),
        ("claims", || load(calcite_mod_claims::Claims::default())),
        ("nochatreports", || load(calcite_mod_no_chat_reports::NoChatReports::from_file())),
        ("copper_rails", || load(calcite_mod_copper_rails::CopperRails::default())),
        ("shulkerboxtooltip", || load(calcite_mod_shulker_box_tooltip::ShulkerBoxTooltip::default())),
        ("clumps", || load(calcite_mod_clumps::Clumps)),
        ("xaerolib", || load(calcite_mod_xaero::XaeroLib::default())),
        ("xaerominimap", || load(calcite_mod_xaero::MapMod::minimap())),
        ("xaeroworldmap", || load(calcite_mod_xaero::MapMod::world_map())),
        ("chunky", || load(calcite_mod_chunky::Chunky::default())),
    ]
}
