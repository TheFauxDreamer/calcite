//! The Aether's settings (`AetherConfig`), as Forge Config API Port reads and writes them: `config/aether-common.toml`
//! and `config/aether-server.toml`. Read once at startup; a file that is missing, or lacks a setting, is written again
//! with every setting and its comment. The client's and the start-up settings do nothing on a server.

use std::fmt::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{PoisonError, RwLock};

use toml::{Table, Value};

const COMMON_FILE: &str = "config/aether-common.toml";
const SERVER_FILE: &str = "config/aether-server.toml";
const SERVER_FILE_NAME: &str = "aether-server.toml";
/// The channel Forge Config API Port gives clients the server's settings on (`ConfigFilePayload`). A client has none of
/// its own for `aether-server.toml`, and fails in the Aether without them.
pub const SYNC: &str = "forgeconfigapiport:config_file";

enum Default {
    Flag(bool),
    Int(i64),
    Text(&'static str),
    Texts(&'static [&'static str]),
}

struct Entry {
    section: &'static str,
    comment: &'static str,
    key: &'static str,
    default: Default,
}

const COMMON: &[Entry] = &[
    Entry { section: "Gameplay", comment: "Use the default Accessories menu instead of the Aether's Accessories Menu. WARNING: Do not enable this without emptying your equipped accessories", key: "Use default Accessories' menu", default: Default::Flag(false) },
    Entry { section: "Gameplay", comment: "On world creation, the player is given an Aether Portal Frame item to automatically go to the Aether with", key: "Gives player Aether Portal Frame item", default: Default::Flag(false) },
    Entry { section: "Gameplay", comment: "When the player enters the Aether, they are given a Book of Lore and Golden Parachutes as starting loot", key: "Gives starting loot on entry", default: Default::Flag(true) },
    Entry { section: "Gameplay", comment: "Moves the message for when a player attacks the Slider with an incorrect item to be above the hotbar instead of in chat", key: "Reposition attack message above hotbar", default: Default::Flag(false) },
    Entry { section: "Gameplay", comment: "Determines whether the Sun Spirit's dialogue when meeting him should play through every time you meet him", key: "Repeat Sun Spirit's battle dialogue", default: Default::Flag(true) },
    Entry { section: "Gameplay", comment: "Determines if a message that links The Aether mod's Patreon should show", key: "Show Patreon message", default: Default::Flag(true) },
    Entry { section: "Data Pack", comment: "Sets the Aether Temporary Freezing data pack to be added to new worlds automatically", key: "Add Temporary Freezing automatically", default: Default::Flag(false) },
    Entry { section: "Data Pack", comment: "Sets the Aether Ruined Portals data pack to be added to new worlds automatically", key: "Add Ruined Portals automatically", default: Default::Flag(false) },
    Entry { section: "Modpack", comment: "Enables code and data pack features used for modifying Aether Portals when Immersive Portals is installed", key: "Enables Immersive Portals compatibility", default: Default::Flag(true) },
];

const SERVER: &[Entry] = &[
    Entry { section: "Gameplay", comment: "Vanilla's beds will explode in the Aether", key: "Beds explode", default: Default::Flag(false) },
    Entry { section: "Gameplay", comment: "Tools that aren't from the Aether will mine Aether blocks slower than tools that are from the Aether", key: "Debuff non-Aether tools", default: Default::Flag(true) },
    Entry { section: "Gameplay", comment: "Ambrosium Shards can be eaten to restore a half heart of health", key: "Ambrosium Shards are edible", default: Default::Flag(true) },
    Entry { section: "Gameplay", comment: "Makes Berry Bushes and Bush Stems behave consistently with Sweet Berry Bushes", key: "Berry Bush consistency", default: Default::Flag(false) },
    Entry { section: "Gameplay", comment: "Makes Crystal Fruit Leaves behave consistently with Sweet Berry Bushes", key: "Crystal Fruit Leaves consistency", default: Default::Flag(false) },
    Entry { section: "Gameplay", comment: "Gummy Swets when eaten restore full health instead of full hunger", key: "Gummy Swets restore health", default: Default::Flag(false) },
    Entry { section: "Gameplay", comment: "Determines the limit of the amount of Life Shards a player can consume to increase their health", key: "Maximum consumable Life Shards", default: Default::Int(10) },
    Entry { section: "Gameplay", comment: "Determines the cooldown in ticks for the Hammer of Kingbdogz's ability", key: "Cooldown for the Hammer of Kingbdogz projectile", default: Default::Int(50) },
    Entry { section: "Gameplay", comment: "Determines the cooldown in ticks for the Cloud Staff's ability", key: "Cooldown for the Cloud Staff", default: Default::Int(40) },
    Entry { section: "Gameplay", comment: "Makes armor abilities depend on wearing the respective gloves belonging to an armor set", key: "Require gloves for set abilities", default: Default::Flag(true) },
    Entry { section: "Loot", comment: "Allows the Golden Feather to spawn in the Silver Dungeon loot table", key: "Golden Feather in loot", default: Default::Flag(false) },
    Entry { section: "Loot", comment: "Allows the Valkyrie Cape to spawn in the Silver Dungeon loot table", key: "Valkyrie Cape in loot", default: Default::Flag(true) },
    Entry { section: "World Generation", comment: "Determines whether the Aether should generate Tall Grass blocks on terrain or not", key: "Generate Tall Grass in the Aether", default: Default::Flag(true) },
    Entry { section: "World Generation", comment: "Determines whether Holiday Trees should always be able to generate when exploring new chunks in the Aether, if true, this overrides 'Generate Holiday Trees seasonally'", key: "Generate Holiday Trees always", default: Default::Flag(false) },
    Entry { section: "World Generation", comment: "Determines whether Holiday Trees should be able to generate during the time frame of December and January when exploring new chunks in the Aether, only works if 'Generate Holiday Trees always' is set to false", key: "Generate Holiday Trees seasonally", default: Default::Flag(true) },
    Entry { section: "Multiplayer", comment: "Makes the Invisibility Cloak more balanced in PVP by disabling equipment invisibility temporarily after attacks", key: "Balance Invisibility Cloak for PVP", default: Default::Flag(false) },
    Entry { section: "Multiplayer", comment: "Sets the time in ticks that it takes for the player to become fully invisible again after attacking when wearing an Invisibility Cloak; only works with 'Balance Invisibility Cloak for PVP'", key: "Invisibility Cloak visibility timer", default: Default::Int(50) },
    Entry { section: "Multiplayer", comment: "Makes it so that only whitelisted users or anyone with permission level 4 can use the Sun Altar on a server", key: "Only whitelisted users access Sun Altars", default: Default::Flag(false) },
    Entry { section: "Multiplayer", comment: "Configures what dimensions are able to have their time changed by the Sun Altar", key: "Configure Sun Altar dimensions", default: Default::Texts(&["aether:the_aether"]) },
    Entry { section: "Modpack", comment: "Spawns the player in the Aether dimension; this is best enabled alongside other modpack configuration to avoid issues", key: "Spawns the player in the Aether", default: Default::Flag(false) },
    Entry { section: "Modpack", comment: "Prevents the Aether Portal from being created normally in the mod", key: "Disables Aether Portal creation", default: Default::Flag(false) },
    Entry { section: "Modpack", comment: "Prevents the player from falling back to the Overworld when they fall out of the Aether", key: "Disables falling into the Overworld", default: Default::Flag(false) },
    Entry { section: "Modpack", comment: "Removes eternal day so that the Aether has a normal daylight cycle even before defeating the Sun Spirit", key: "Disables eternal day", default: Default::Flag(false) },
    Entry { section: "Modpack", comment: "Sets the Aether's time cycle to be the same length as the Overworld's", key: "Overworld-length Aether time cycle", default: Default::Flag(false) },
    Entry { section: "Modpack", comment: "Syncs the Aether's time cycle to the Overworld's", key: "Syncs time cycles", default: Default::Flag(false) },
    Entry { section: "Modpack", comment: "Sets the ID of the dimension that the Aether Portal will send the player to", key: "Sets portal destination dimension", default: Default::Text("aether:the_aether") },
    Entry { section: "Modpack", comment: "Sets the ID of the dimension that the Aether Portal will return the player to", key: "Sets portal return dimension", default: Default::Text("minecraft:overworld") },
];

/// The settings the server's code reads.
#[derive(Clone, Debug)]
pub struct Config {
    pub use_default_accessories_menu: bool,
    pub start_with_portal: bool,
    pub enable_startup_loot: bool,
    pub reposition_slider_message: bool,
    pub repeat_sun_spirit_dialogue: bool,
    pub show_patreon_message: bool,
    pub add_temporary_freezing_automatically: bool,
    pub add_ruined_portal_automatically: bool,
    pub enable_immersive_portals_compatibility: bool,
    pub enable_bed_explosions: bool,
    pub tools_debuff: bool,
    pub edible_ambrosium: bool,
    pub berry_bush_consistency: bool,
    pub crystal_leaves_consistency: bool,
    pub healing_gummy_swets: bool,
    pub maximum_life_shards: i32,
    pub hammer_of_kingbdogz_cooldown: i32,
    pub cloud_staff_cooldown: i32,
    pub require_gloves: bool,
    pub spawn_golden_feather: bool,
    pub spawn_valkyrie_cape: bool,
    pub generate_tall_grass: bool,
    pub generate_holiday_tree_always: bool,
    pub generate_holiday_tree_seasonally: bool,
    pub balance_invisibility_cloak: bool,
    pub invisibility_visibility_time: i32,
    pub sun_altar_whitelist: bool,
    pub sun_altar_dimensions: Vec<String>,
    pub spawn_in_aether: bool,
    pub disable_aether_portal: bool,
    pub disable_falling_to_overworld: bool,
    pub disable_eternal_day: bool,
    pub normal_length_aether_time: bool,
    pub sync_aether_time: bool,
    pub portal_destination_dimension: String,
    pub portal_return_dimension: String,
}

struct Files {
    config: Config,
    common: Table,
    server: Table,
}

/// The settings in use. A change leaves the old ones behind, as code may still be reading them.
static FILES: RwLock<Option<&'static Files>> = RwLock::new(None);
/// Whether the settings changed since the players were last told them.
static CHANGED: AtomicBool = AtomicBool::new(false);

fn install(common: Table, server: Table) -> &'static Files {
    let files: &'static Files = Box::leak(Box::new(Files { config: Config::of(&common, &server), common, server }));
    *FILES.write().unwrap_or_else(PoisonError::into_inner) = Some(files);
    files
}

fn files() -> &'static Files {
    let known = *FILES.read().unwrap_or_else(PoisonError::into_inner);
    known.unwrap_or_else(|| install(complete(COMMON, &Table::new()).0, complete(SERVER, &Table::new()).0))
}

pub fn config() -> &'static Config {
    &files().config
}

/// `AetherConfig.SERVER.sun_altar_whitelist.set` and `save`.
pub fn set_sun_altar_whitelist(on: bool) {
    let files = files();
    let mut server = files.server.clone();
    put(&mut server, "Multiplayer", "Only whitelisted users access Sun Altars", on);
    install(files.common.clone(), server.clone());
    write(Path::new(SERVER_FILE), SERVER, &server);
    CHANGED.store(true, Ordering::Relaxed);
}

/// `ConfigFilePayload` of the server's settings, as their file has them.
pub fn synced() -> Vec<u8> {
    let contents = std::fs::read(SERVER_FILE).unwrap_or_else(|_| written(&arranged(SERVER, ""), &files().server).into_bytes());
    let mut data = Vec::with_capacity(contents.len() + 32);
    calcite_protocol::write_utf(&mut data, SERVER_FILE_NAME, 32767).expect("the name is short");
    calcite_protocol::write_varint(&mut data, contents.len() as i32);
    data.extend_from_slice(&contents);
    data
}

/// The settings to tell the players at the end of a tick in which a command changed them, `syncPendingConfigs`.
pub fn take_changed() -> Option<Vec<u8>> {
    CHANGED.swap(false, Ordering::Relaxed).then(synced)
}

/// `AetherConfig.COMMON.show_patreon_message.set(false)` and `save`.
pub fn hide_patreon_message() {
    let files = files();
    let mut common = files.common.clone();
    put(&mut common, "Gameplay", "Show Patreon message", false);
    install(common.clone(), files.server.clone());
    write(Path::new(COMMON_FILE), COMMON, &common);
}

fn put(table: &mut Table, section: &str, key: &str, on: bool) {
    if let Some(Value::Table(section)) = table.get_mut(section) {
        section.insert(key.to_owned(), Value::Boolean(on));
    }
}

fn write(file: &Path, entries: &[Entry], table: &Table) {
    let before = std::fs::read_to_string(file).unwrap_or_default();
    let result = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(file, written(&arranged(entries, &before), table)));
    if let Err(error) = result {
        crate::log::warn(&format!("Couldn't write {}: {error}", file.display()));
    }
}

/// A setting by its path, `[Loot, Golden Feather in loot]`: `ConfigSerializationUtil.deserialize`, which looks in the
/// server's settings, then the common ones.
pub fn flag(path: &str) -> Option<bool> {
    let path = path.replace(['[', ']'], "");
    let (section, key) = path.split_once(", ")?;
    let files = files();
    [&files.server, &files.common].into_iter().find_map(|table| table.get(section)?.get(key)?.as_bool())
}

impl Entry {
    fn value(&self) -> Value {
        match self.default {
            Default::Flag(flag) => Value::Boolean(flag),
            Default::Int(int) => Value::Integer(int),
            Default::Text(text) => Value::String(text.to_owned()),
            Default::Texts(texts) => Value::Array(texts.iter().map(|text| Value::String((*text).to_owned())).collect()),
        }
    }

    fn takes(&self, value: &Value) -> bool {
        match self.default {
            Default::Flag(_) => value.is_bool(),
            Default::Int(_) => value.is_integer(),
            Default::Text(_) => value.is_str(),
            Default::Texts(_) => value.as_array().is_some_and(|list| list.iter().all(Value::is_str)),
        }
    }
}

/// `ModConfigSpec.correct`: every setting, from the file where it has a fitting one; and whether the file had them all.
fn complete(entries: &[Entry], read: &Table) -> (Table, bool) {
    let mut table = Table::new();
    let mut whole = true;
    for entry in entries {
        let found = read.get(entry.section).and_then(|section| section.get(entry.key)).filter(|value| entry.takes(value)).cloned();
        whole &= found.is_some();
        let section = table.entry(entry.section).or_insert_with(|| Value::Table(Table::new()));
        if let Value::Table(section) = section {
            section.insert(entry.key.to_owned(), found.unwrap_or_else(|| entry.value()));
        }
    }
    (table, whole)
}

/// The settings in the order the file keeps: those it had stay where they were, and the rest follow in their own order.
fn arranged<'a>(entries: &'a [Entry], before: &str) -> Vec<&'a Entry> {
    let bare = |name: &str| name.trim().trim_matches('"').to_owned();
    let mut sections: Vec<String> = Vec::new();
    let mut keys: Vec<(String, String)> = Vec::new();
    for line in before.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|name| name.strip_suffix(']')) {
            sections.push(bare(name));
        } else if let (Some(section), Some((key, _)), false) = (sections.last(), line.split_once('='), line.starts_with('#')) {
            keys.push((section.clone(), bare(key)));
        }
    }
    let mut known: Vec<&str> = Vec::new();
    for entry in entries {
        if !known.contains(&entry.section) {
            known.push(entry.section);
        }
    }
    let place = |entry: &Entry| {
        let section = sections.iter().position(|section| section == entry.section);
        let own = known.iter().position(|section| *section == entry.section);
        let key = keys.iter().position(|(section, key)| section == entry.section && key == entry.key);
        (section.is_none(), section.or(own), key.is_none(), key)
    };
    let mut arranged: Vec<&Entry> = entries.iter().collect();
    arranged.sort_by_key(|entry| place(entry));
    arranged
}

fn written(entries: &[&Entry], table: &Table) -> String {
    let mut out = String::new();
    let mut section = "";
    for entry in entries {
        if entry.section != section {
            if !section.is_empty() {
                out.push('\n');
            }
            section = entry.section;
            let quoted = if section.contains(' ') { format!("\"{section}\"") } else { section.to_owned() };
            let _ = writeln!(out, "[{quoted}]");
        }
        let value = table.get(entry.section).and_then(|section| section.get(entry.key)).cloned().unwrap_or_else(|| entry.value());
        let _ = writeln!(out, "\t#{}\n\t\"{}\" = {value}", entry.comment, entry.key);
    }
    out
}

fn read(file: &Path, entries: &[Entry]) -> Table {
    let found = std::fs::read_to_string(file).ok().and_then(|text| match text.parse::<Table>() {
        Ok(table) => Some(table),
        Err(error) => {
            crate::log::warn(&format!("Couldn't read {}: {error}", file.display()));
            None
        }
    });
    let (table, whole) = complete(entries, found.as_ref().unwrap_or(&Table::new()));
    if !whole {
        write(file, entries, &table);
    }
    table
}

pub fn load(directory: &Path) {
    let common = read(&directory.join(COMMON_FILE), COMMON);
    let server = read(&directory.join(SERVER_FILE), SERVER);
    install(common, server);
}

impl Config {
    fn of(common: &Table, server: &Table) -> Config {
        let get = |table: &Table, section: &str, key: &str| table.get(section).and_then(|section| section.get(key)).cloned().expect("a completed config has every setting");
        let flag = |table: &Table, section: &str, key: &str| get(table, section, key).as_bool().expect("a completed setting has its type");
        let int = |table: &Table, section: &str, key: &str| get(table, section, key).as_integer().expect("a completed setting has its type") as i32;
        let text = |table: &Table, section: &str, key: &str| get(table, section, key).as_str().expect("a completed setting has its type").to_owned();
        let texts = |table: &Table, section: &str, key: &str| {
            let list = get(table, section, key);
            list.as_array().into_iter().flatten().filter_map(|text| text.as_str().map(str::to_owned)).collect()
        };
        Config {
            use_default_accessories_menu: flag(common, "Gameplay", "Use default Accessories' menu"),
            start_with_portal: flag(common, "Gameplay", "Gives player Aether Portal Frame item"),
            enable_startup_loot: flag(common, "Gameplay", "Gives starting loot on entry"),
            reposition_slider_message: flag(common, "Gameplay", "Reposition attack message above hotbar"),
            repeat_sun_spirit_dialogue: flag(common, "Gameplay", "Repeat Sun Spirit's battle dialogue"),
            show_patreon_message: flag(common, "Gameplay", "Show Patreon message"),
            add_temporary_freezing_automatically: flag(common, "Data Pack", "Add Temporary Freezing automatically"),
            add_ruined_portal_automatically: flag(common, "Data Pack", "Add Ruined Portals automatically"),
            enable_immersive_portals_compatibility: flag(common, "Modpack", "Enables Immersive Portals compatibility"),
            enable_bed_explosions: flag(server, "Gameplay", "Beds explode"),
            tools_debuff: flag(server, "Gameplay", "Debuff non-Aether tools"),
            edible_ambrosium: flag(server, "Gameplay", "Ambrosium Shards are edible"),
            berry_bush_consistency: flag(server, "Gameplay", "Berry Bush consistency"),
            crystal_leaves_consistency: flag(server, "Gameplay", "Crystal Fruit Leaves consistency"),
            healing_gummy_swets: flag(server, "Gameplay", "Gummy Swets restore health"),
            maximum_life_shards: int(server, "Gameplay", "Maximum consumable Life Shards"),
            hammer_of_kingbdogz_cooldown: int(server, "Gameplay", "Cooldown for the Hammer of Kingbdogz projectile"),
            cloud_staff_cooldown: int(server, "Gameplay", "Cooldown for the Cloud Staff"),
            require_gloves: flag(server, "Gameplay", "Require gloves for set abilities"),
            spawn_golden_feather: flag(server, "Loot", "Golden Feather in loot"),
            spawn_valkyrie_cape: flag(server, "Loot", "Valkyrie Cape in loot"),
            generate_tall_grass: flag(server, "World Generation", "Generate Tall Grass in the Aether"),
            generate_holiday_tree_always: flag(server, "World Generation", "Generate Holiday Trees always"),
            generate_holiday_tree_seasonally: flag(server, "World Generation", "Generate Holiday Trees seasonally"),
            balance_invisibility_cloak: flag(server, "Multiplayer", "Balance Invisibility Cloak for PVP"),
            invisibility_visibility_time: int(server, "Multiplayer", "Invisibility Cloak visibility timer"),
            sun_altar_whitelist: flag(server, "Multiplayer", "Only whitelisted users access Sun Altars"),
            sun_altar_dimensions: texts(server, "Multiplayer", "Configure Sun Altar dimensions"),
            spawn_in_aether: flag(server, "Modpack", "Spawns the player in the Aether"),
            disable_aether_portal: flag(server, "Modpack", "Disables Aether Portal creation"),
            disable_falling_to_overworld: flag(server, "Modpack", "Disables falling into the Overworld"),
            disable_eternal_day: flag(server, "Modpack", "Disables eternal day"),
            normal_length_aether_time: flag(server, "Modpack", "Overworld-length Aether time cycle"),
            sync_aether_time: flag(server, "Modpack", "Syncs time cycles"),
            portal_destination_dimension: text(server, "Modpack", "Sets portal destination dimension"),
            portal_return_dimension: text(server, "Modpack", "Sets portal return dimension"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_keeps_the_order_it_had() {
        let before = "[Modpack]\n\"Disables Aether Portal creation\" = true\n#\"Beds explode\" = true\n[Loot]\n\"Valkyrie Cape in loot\" = false\n";
        let keys: Vec<&str> = arranged(SERVER, before).iter().map(|entry| entry.key).collect();
        assert_eq!(keys[..3], ["Disables Aether Portal creation", "Spawns the player in the Aether", "Disables falling into the Overworld"]);
        let loot = keys.iter().position(|key| *key == "Valkyrie Cape in loot").unwrap();
        assert_eq!(keys[loot + 1..loot + 3], ["Golden Feather in loot", "Beds explode"]);
        assert_eq!(keys.len(), SERVER.len());
        assert!(arranged(SERVER, "").iter().map(|entry| entry.key).eq(SERVER.iter().map(|entry| entry.key)));
    }
}
