//! `config/shulkerboxtooltip.json5`, read and written as the original's `ConfigurationHandler` does: every category is
//! kept, the client ones included, and the file is rewritten at startup with the original's comments.

use std::fs;
use std::path::Path;

use calcite_mod_api::LogLevel;
use serde_json::{Map, Value};

use crate::json5;

pub const FILE: &str = "shulkerboxtooltip.json5";

/// How the ender chest's contents reach clients (`Configuration.EnderChestSyncType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnderChestSync {
    None,
    Active,
    Passive,
}

impl EnderChestSync {
    pub fn name(self) -> &'static str {
        match self {
            EnderChestSync::None => "NONE",
            EnderChestSync::Active => "ACTIVE",
            EnderChestSync::Passive => "PASSIVE",
        }
    }

    fn named(name: &str) -> Option<EnderChestSync> {
        [EnderChestSync::None, EnderChestSync::Active, EnderChestSync::Passive].into_iter().find(|sync| sync.name() == name)
    }
}

/// The settings, with enum values kept as their names.
#[derive(Debug, Clone, PartialEq)]
pub struct Configuration {
    pub enable: bool,
    pub swap_modes: bool,
    pub always_on: bool,
    pub compact_preview_nbt_behavior: &'static str,
    pub compact_preview_order: &'static str,
    pub default_max_row_size: i32,
    pub server_integration: bool,
    pub theme: &'static str,
    pub theme_bundle: &'static str,
    pub position: &'static str,
    pub short_item_counts: bool,
    pub generic_container_preview: bool,
    pub show_key_hints: bool,
    pub tooltip_type: &'static str,
    pub loot_table_info_type: &'static str,
    pub hide_shulker_box_lore: bool,
    pub client_integration: bool,
    pub ender_chest_sync: EnderChestSync,
}

impl Default for Configuration {
    fn default() -> Configuration {
        Configuration {
            enable: true,
            swap_modes: false,
            always_on: false,
            compact_preview_nbt_behavior: "SEPARATE",
            compact_preview_order: "STACK_SIZE",
            default_max_row_size: 9,
            server_integration: true,
            theme: "SHULKERBOXTOOLTIP",
            theme_bundle: "VANILLA",
            position: "INSIDE",
            short_item_counts: true,
            generic_container_preview: true,
            show_key_hints: true,
            tooltip_type: "MOD",
            loot_table_info_type: "HIDE",
            hide_shulker_box_lore: false,
            client_integration: true,
            ender_chest_sync: EnderChestSync::Active,
        }
    }
}

const NBT_BEHAVIORS: [&str; 3] = ["IGNORE", "FIRST_ITEM", "SEPARATE"];
const PREVIEW_ORDERS: [&str; 2] = ["STACK_SIZE", "PREVIEW_ORDER"];
const THEMES: [&str; 2] = ["SHULKERBOXTOOLTIP", "VANILLA"];
const BUNDLE_THEMES: [&str; 3] = ["SHULKERBOXTOOLTIP", "VANILLA", "VANILLA_PLUS"];
const POSITIONS: [&str; 4] = ["INSIDE", "OUTSIDE", "OUTSIDE_TOP", "OUTSIDE_BOTTOM"];
const TOOLTIP_TYPES: [&str; 3] = ["VANILLA", "MOD", "NONE"];
const LOOT_TABLE_INFO: [&str; 3] = ["HIDE", "SIMPLE", "ADVANCED"];
/// `GreaterThanZero`'s message, as Java writes the component into a log line.
const NOT_ABOVE_ZERO: &str = "translation{key='shulkerboxtooltip.config.validator.greater_than_zero', args=[]}";

/// A line for the server log.
pub type Note = (LogLevel, String);

/// `ConfigurationHandler.register`: reads the file, or the defaults when it is missing or broken, then writes it back.
pub fn register(path: &Path) -> (Configuration, Vec<Note>) {
    let (config, mut notes) = load(path);
    if let Err(error) = fs::create_dir_all(path.parent().unwrap_or(Path::new("."))).and_then(|()| fs::write(path, render(&config))) {
        notes.push((LogLevel::Error, format!("[ShulkerBoxTooltip] Failed to save configuration\n{error}")));
    }
    (config, notes)
}

fn load(path: &Path) -> (Configuration, Vec<Note>) {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return (Configuration::default(), vec![(LogLevel::Info, "[ShulkerBoxTooltip] Could not find configuration file, creating default file".to_owned())]);
        }
        Err(error) => return (Configuration::default(), vec![failed(&error.to_string())]),
    };
    let object = match json5::parse(&text) {
        Ok(Value::Object(object)) => object,
        Ok(_) => return (Configuration::default(), vec![failed("the file is not an object")]),
        Err(error) => return (Configuration::default(), vec![failed(&error)]),
    };
    let config = read(&object);
    if config.default_max_row_size <= 0 {
        return (Configuration::default(), vec![(LogLevel::Error, format!("[ShulkerBoxTooltip] Failed to load configuration, using default values: {NOT_ABOVE_ZERO}"))]);
    }
    (config, Vec::new())
}

fn failed(reason: &str) -> Note {
    (LogLevel::Error, format!("[ShulkerBoxTooltip] Failed to load configuration, using default values\n{reason}"))
}

/// Jankson's `fromJson`: each field the file gives with the right kind of value replaces the default.
fn read(object: &Map<String, Value>) -> Configuration {
    let mut config = Configuration::default();
    let category = |name: &str| object.get(name).and_then(Value::as_object);
    if let Some(preview) = category("preview") {
        flag(preview, "enable", &mut config.enable);
        flag(preview, "swapModes", &mut config.swap_modes);
        flag(preview, "alwaysOn", &mut config.always_on);
        choice(preview, "compactPreviewNbtBehavior", &NBT_BEHAVIORS, &mut config.compact_preview_nbt_behavior);
        choice(preview, "compactPreviewOrder", &PREVIEW_ORDERS, &mut config.compact_preview_order);
        if let Some(size) = preview.get("defaultMaxRowSize").and_then(Value::as_i64).and_then(|size| i32::try_from(size).ok()) {
            config.default_max_row_size = size;
        }
        flag(preview, "serverIntegration", &mut config.server_integration);
        choice(preview, "theme", &THEMES, &mut config.theme);
        choice(preview, "themeBundle", &BUNDLE_THEMES, &mut config.theme_bundle);
        choice(preview, "position", &POSITIONS, &mut config.position);
        flag(preview, "shortItemCounts", &mut config.short_item_counts);
        flag(preview, "genericContainerPreview", &mut config.generic_container_preview);
    }
    if let Some(tooltip) = category("tooltip") {
        flag(tooltip, "showKeyHints", &mut config.show_key_hints);
        choice(tooltip, "type", &TOOLTIP_TYPES, &mut config.tooltip_type);
        choice(tooltip, "lootTableInfoType", &LOOT_TABLE_INFO, &mut config.loot_table_info_type);
        flag(tooltip, "hideShulkerBoxLore", &mut config.hide_shulker_box_lore);
    }
    if let Some(server) = category("server") {
        flag(server, "clientIntegration", &mut config.client_integration);
        if let Some(sync) = server.get("enderChestSyncType").and_then(Value::as_str).and_then(EnderChestSync::named) {
            config.ender_chest_sync = sync;
        }
    }
    config
}

fn flag(object: &Map<String, Value>, key: &str, field: &mut bool) {
    if let Some(value) = object.get(key).and_then(Value::as_bool) {
        *field = value;
    }
}

fn choice(object: &Map<String, Value>, key: &str, names: &[&'static str], field: &mut &'static str) {
    if let Some(name) = object.get(key).and_then(Value::as_str).and_then(|value| names.iter().find(|name| **name == value)) {
        *field = name;
    }
}

/// The file as Jankson writes it (`toJson(true, true)`), comments included.
pub fn render(config: &Configuration) -> String {
    let quoted = |name: &str| format!("\"{name}\"");
    format!(
        "{{\n\t\"preview\": {{\n\t\t/* Toggles the shulker box preview.\n\t\t   (default value: true)\n\t\t*/\n\t\t\"enable\": {enable},\n\t\t/* Swaps the preview modes.\n\t\t   If true, pressing the preview key will show the full preview instead.\n\t\t   (default value: false)\n\t\t*/\n\t\t\"swapModes\": {swapModes},\n\t\t/* If on, the preview is always displayed, regardless of the preview key being pressed.\n\t\t   (default value: false)\n\t\t*/\n\t\t\"alwaysOn\": {alwaysOn},\n\t\t/* In compact mode, how should items with the same ID but different component data be compacted?\n\t\t   IGNORE: Ignores component data\n\t\t   FIRST_ITEM: Items are displayed as all having the same component as the first item\n\t\t   SEPARATE: Separates items with different component data\n\t\t   (default value: SEPARATE)\n\t\t*/\n\t\t\"compactPreviewNbtBehavior\": {compactPreviewNbtBehavior},\n\t\t/* How compact preview items should be ordered.\n\t\t   STACK_SIZE: Sort stacks by size, largest first.\n\t\t   PREVIEW_ORDER: Preserve the order of items as they appear in the container preview.\n\t\t   (default value: STACK_SIZE)\n\t\t*/\n\t\t\"compactPreviewOrder\": {compactPreviewOrder},\n\t\t/* The max number of items in a row.\n\t\t   May not affect modded containers.\n\t\t   (default value: 9)\n\t\t*/\n\t\t\"defaultMaxRowSize\": {defaultMaxRowSize},\n\t\t/* If on, the client will try to send packets to servers to allow extra preview information such as ender chest previews.\n\t\t   (default value: true)\n\t\t*/\n\t\t\"serverIntegration\": {serverIntegration},\n\t\t/* The theme to use for preview windows.\n\t\t   SHULKERBOXTOOLTIP: ShulkerBoxTooltip's default look and feel.\n\t\t   VANILLA: Mimics the style of vanilla bundle previews.\n\t\t   (default value: SHULKERBOXTOOLTIP)\n\t\t*/\n\t\t\"theme\": {theme},\n\t\t/* The theme to use for bundle preview windows.\n\t\t   VANILLA: Fully disable ShulkerBoxTooltip's changes to bundles.\n\t\t   VANILLA_PLUS: Mimics vanilla theme, with enhancements like no size limit and preview locking.\n\t\t   SHULKERBOXTOOLTIP: ShulkerBoxTooltip's custom look and feel.\n\t\t   (default value: VANILLA)\n\t\t*/\n\t\t\"themeBundle\": {themeBundle},\n\t\t/* The position of the preview window.\n\t\t   INSIDE: Inside the item's tooltip.\n\t\t   OUTSIDE: Outside the item's tooltip, moves depending on the screen borders.\n\t\t   OUTSIDE_TOP: Always at the top of the item's tooltip.\n\t\t   OUTSIDE_BOTTOM: Always at the bottom of the item's tooltip.\n\t\t   (default value: INSIDE)\n\t\t*/\n\t\t\"position\": {position},\n\t\t/* If on, large item counts in compact previews will be shortened.\n\t\t   (default value: true)\n\t\t*/\n\t\t\"shortItemCounts\": {shortItemCounts},\n\t\t/* If on, items with the container data component that are not explicitly supported\n\t\t   will still show a preview, as if they were a shulker box.\n\t\t   (default value: true)\n\t\t*/\n\t\t\"genericContainerPreview\": {genericContainerPreview}\n\t}},\n\t\"tooltip\": {{\n\t\t/* Controls whether the key hints in the container's tooltip should be displayed.\n\t\t   (default value: true)\n\t\t*/\n\t\t\"showKeyHints\": {showKeyHints},\n\t\t/* The tooltip to use.\n\t\t   VANILLA: The vanilla tooltip (shows the first 5 items)\n\t\t   MOD: The mod's tooltip\n\t\t   NONE: No tooltip\n\t\t   (default value: MOD)\n\t\t*/\n\t\t\"type\": {tooltipType},\n\t\t/* Shows info about the current loot table of the item if present.\n\t\t   Visible only when Tooltip Type is set to Modded.\n\t\t   HIDE: No loot table info, default.\n\t\t   SIMPLE: Displays whether the stack uses a loot table.\n\t\t   ADVANCED: Shows the loot table used by the item.\n\t\t   (default value: HIDE)\n\t\t*/\n\t\t\"lootTableInfoType\": {lootTableInfoType},\n\t\t/* If on, the mod hides the custom text on shulker box tooltips.\n\t\t   Use this option when a server-side preview data pack clashes with the mod.\n\t\t   (default value: false)\n\t\t*/\n\t\t\"hideShulkerBoxLore\": {hideShulkerBoxLore}\n\t}},\n\t\"server\": {{\n\t\t/* If on, the server will be able to provide extra information about containers to the clients with the mod installed.\n\t\t   Disabling this option will disable all the options below.\n\t\t   (default value: true)\n\t\t*/\n\t\t\"clientIntegration\": {clientIntegration},\n\t\t/* Changes the way the ender chest content preview is synchronized.\n\t\t   NONE: No synchronization, prevents clients from seeing a preview of their ender chest.\n\t\t   ACTIVE: Ender chest contents are synchronized when changed.\n\t\t   PASSIVE: Ender chest contents are synchronized when the client opens a preview.\n\t\t   (default value: ACTIVE)\n\t\t*/\n\t\t\"enderChestSyncType\": {enderChestSyncType}\n\t}}\n}}",
        enable = config.enable,
        swapModes = config.swap_modes,
        alwaysOn = config.always_on,
        compactPreviewNbtBehavior = quoted(config.compact_preview_nbt_behavior),
        compactPreviewOrder = quoted(config.compact_preview_order),
        defaultMaxRowSize = config.default_max_row_size,
        serverIntegration = config.server_integration,
        theme = quoted(config.theme),
        themeBundle = quoted(config.theme_bundle),
        position = quoted(config.position),
        shortItemCounts = config.short_item_counts,
        genericContainerPreview = config.generic_container_preview,
        showKeyHints = config.show_key_hints,
        tooltipType = quoted(config.tooltip_type),
        lootTableInfoType = quoted(config.loot_table_info_type),
        hideShulkerBoxLore = config.hide_shulker_box_lore,
        clientIntegration = config.client_integration,
        enderChestSyncType = quoted(config.ender_chest_sync.name()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_file_reads_back_to_the_defaults() {
        let text = render(&Configuration::default());
        assert_eq!(read(json5::parse(&text).unwrap().as_object().unwrap()), Configuration::default());
        assert!(text.starts_with("{\n\t\"preview\": {\n\t\t/* Toggles the shulker box preview."));
        assert!(text.ends_with("\"enderChestSyncType\": \"ACTIVE\"\n\t}\n}"));
    }

    #[test]
    fn settings_from_the_file_win_and_bad_ones_keep_the_default() {
        let text = render(&Configuration::default()).replace("\"enderChestSyncType\": \"ACTIVE\"", "\"enderChestSyncType\": \"PASSIVE\"").replace("\"theme\": \"SHULKERBOXTOOLTIP\"", "\"theme\": \"PINK\"");
        let config = read(json5::parse(&text).unwrap().as_object().unwrap());
        assert_eq!(config.ender_chest_sync, EnderChestSync::Passive);
        assert_eq!(config.theme, "SHULKERBOXTOOLTIP");
    }
}
