//! `RecipeManagerMixin`: the recipes for the beehives and copper buttons the config turns off are left out of the
//! recipe map. They stay in the recipe registry, as in Java: `/recipe` still names them (and `*` still counts them, as
//! `getLearnableRecipes` was gathered first), but nothing crafts them, they have no displays, and advancement rewards
//! and saved recipe books skip them.

const WOODS: [&str; 12] = ["acacia", "bamboo", "birch", "cherry", "crimson", "dark_oak", "jungle", "mangrove", "spruce", "pale_oak", "poplar", "warped"];
const COPPER_BUTTONS: [&str; 5] = [
    "friendsandfoes:copper_button",
    "friendsandfoes:waxed_copper_button_from_honeycomb",
    "friendsandfoes:waxed_exposed_copper_button_from_honeycomb",
    "friendsandfoes:waxed_weathered_copper_button_from_honeycomb",
    "friendsandfoes:waxed_oxidized_copper_button_from_honeycomb",
];

fn disabled() -> Vec<String> {
    let config = super::config::config();
    let enabled = [
        config.enable_acacia_beehive,
        config.enable_bamboo_beehive,
        config.enable_birch_beehive,
        config.enable_cherry_beehive,
        config.enable_crimson_beehive,
        config.enable_dark_oak_beehive,
        config.enable_jungle_beehive,
        config.enable_mangrove_beehive,
        config.enable_spruce_beehive,
        config.enable_pale_oak_beehive,
        config.enable_poplar_beehive,
        config.enable_warped_beehive,
    ];
    let mut off: Vec<String> = WOODS.iter().zip(enabled).filter(|(_, on)| !on).map(|(wood, _)| format!("friendsandfoes:{wood}_beehive")).collect();
    if !config.enable_copper_buttons {
        off.extend(COPPER_BUTTONS.iter().map(|id| (*id).to_owned()));
    }
    off
}

/// The recipes the config leaves out of the map, where F&F is.
pub fn unmapped() -> Vec<String> {
    if !super::present() {
        return Vec::new();
    }
    disabled()
}
