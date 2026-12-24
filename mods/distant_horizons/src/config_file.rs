//! `ConfigFileHandler`: `config/DistantHorizons.toml` as DH reads it and writes it back whole.
//!
//! night-config keeps each table in a Java `HashMap`: the keys come out by bucket (`String.hashCode`, spread, masked to
//! the table's capacity), ties in the order they went in, plain values before tables. They go in as the file lists them,
//! then DH adds what is missing in its registration order (`config/entries.txt`). The comments and defaults come from
//! a file DH 3.5.0 wrote from scratch (`config/DistantHorizons.default.toml`), except the defaults that depend on the
//! machine.

use std::collections::HashMap;
use std::path::Path;

use calcite_mod_api::LogLevel;

const TEMPLATE: &str = include_str!("../config/DistantHorizons.default.toml");
const ENTRIES: &str = include_str!("../config/entries.txt");
/// `ModInfo.CONFIG_FILE_VERSION`.
const VERSION: i64 = 6;
const VERSION_KEY: &str = "_version";
pub const FILE: &str = "DistantHorizons.toml";

/// What DH writes for an entry: the comment lines above it, without their indent, and its default.
struct Known {
    comment: Vec<String>,
    default: toml::Value,
}

/// The template's entries by their full path.
fn known() -> HashMap<String, Known> {
    let mut section = String::new();
    let mut comment: Vec<String> = Vec::new();
    let mut found = HashMap::new();
    for line in TEMPLATE.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('#') {
            comment.push(line.trim_start().to_owned());
            continue;
        }
        if let Some(name) = trimmed.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
            section = name.to_owned();
            comment.clear();
            continue;
        }
        let Some((key, raw)) = trimmed.split_once(" = ") else {
            continue;
        };
        let default = format!("value = {raw}").parse::<toml::Table>().ok().and_then(|table| table.get("value").cloned());
        let path = if key == VERSION_KEY || section.is_empty() { key.to_owned() } else { format!("{section}.{key}") };
        if let Some(default) = default {
            found.insert(path, Known { comment: std::mem::take(&mut comment), default });
        }
        comment.clear();
    }
    found
}

/// Defaults that depend on the machine, which the template holds as they were where it was made.
fn machine_default(path: &str) -> Option<toml::Value> {
    match path {
        // `ThreadPresetConfigEventHandler.getDefaultThreadCount`.
        "common.multiThreading.numberOfThreads" => {
            let processors = std::thread::available_parallelism().map_or(1, |count| count.get()) as i64;
            Some(toml::Value::Integer(((processors as f64 * 0.5).ceil() as i64).clamp(1, processors)))
        }
        _ => None,
    }
}

/// The enum values DH accepts for the entries the server reads, by path.
fn enum_values(path: &str) -> Option<&'static [&'static str]> {
    Some(match path {
        "common.worldGenerator.generatorPlan" => &["SURFACE_THEN_CHUNKS", "SURFACE_ONLY", "CHUNKS_ONLY", "DISABLED"],
        "common.worldGenerator.chunkGeneratorMode" => &["PRE_EXISTING_ONLY", "SURFACE", "FEATURES", "INTERNAL_SERVER"],
        "common.lodBuilding.dataCompression" => &["UNCOMPRESSED", "LZ4", "Z_STD_BLOCK", "Z_STD_STREAM", "LZMA2"],
        "common.lodBuilding.worldCompression" => &["MERGE_SAME_BLOCKS", "VISUALLY_EQUAL"],
        _ => return None,
    })
}

fn looks_like_enum(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|character| character.is_ascii_uppercase() || character.is_ascii_digit() || character == '_')
}

/// Java's `Double.toString` for the plain values a config holds.
fn java_double(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e7 { format!("{value:.1}") } else { format!("{value}") }
}

/// What DH keeps of a value from the file (`loadEntry`), or `None` where it takes the default.
fn accept(path: &str, default: &toml::Value, value: &toml::Value) -> Option<toml::Value> {
    use toml::Value::{Array, Boolean, Float, Integer, String as Text};
    let numeric = |text: &str| text.parse::<f64>().is_ok();
    match (default, value) {
        (Integer(_), Integer(_)) | (Boolean(_), Boolean(_)) | (Array(_), Array(_)) => Some(value.clone()),
        (Text(fallback), Text(text)) if looks_like_enum(fallback) => match enum_values(path) {
            Some(known) => known.iter().find(|name| name.eq_ignore_ascii_case(text)).map(|name| Text((*name).to_owned())),
            None => Some(Text(text.to_uppercase())),
        },
        (Text(fallback), Text(text)) if numeric(fallback) => text.parse::<f64>().ok().map(|number| Text(java_double(number))),
        (Text(fallback), Float(number)) if numeric(fallback) => Some(Text(java_double(*number))),
        (Text(fallback), Integer(number)) if numeric(fallback) => Some(Text(java_double(*number as f64))),
        (Text(_), Text(_)) => Some(value.clone()),
        _ => None,
    }
}

/// night-config's way of writing a value.
fn render(value: &toml::Value) -> String {
    match value {
        toml::Value::String(text) => {
            let mut out = String::from('"');
            for character in text.chars() {
                match character {
                    '"' => out.push_str("\\\""),
                    '\\' => out.push_str("\\\\"),
                    '\n' => out.push_str("\\n"),
                    '\t' => out.push_str("\\t"),
                    '\r' => out.push_str("\\r"),
                    control if control.is_control() => out.push_str(&format!("\\u{:04X}", control as u32)),
                    other => out.push(other),
                }
            }
            out.push('"');
            out
        }
        toml::Value::Array(items) => format!("[{}]", items.iter().map(render).collect::<Vec<_>>().join(", ")),
        other => other.to_string(),
    }
}

/// A night-config table: its members in the order they went in.
#[derive(Default)]
struct Table {
    members: Vec<(String, Member)>,
}

enum Member {
    Value(toml::Value),
    Table(Table),
}

impl Table {
    fn table_mut(&mut self, name: &str) -> &mut Table {
        let at = match self.members.iter().position(|(key, _)| key == name) {
            Some(at) => at,
            None => {
                self.members.push((name.to_owned(), Member::Table(Table::default())));
                self.members.len() - 1
            }
        };
        if !matches!(self.members[at].1, Member::Table(_)) {
            self.members[at].1 = Member::Table(Table::default());
        }
        match &mut self.members[at].1 {
            Member::Table(table) => table,
            Member::Value(_) => unreachable!("made a table above"),
        }
    }

    fn at_path_mut(&mut self, path: &[&str]) -> &mut Table {
        path.iter().fold(self, |table, part| table.table_mut(part))
    }

    fn get(&self, path: &[&str]) -> Option<&toml::Value> {
        let (last, parents) = path.split_last()?;
        let mut table = self;
        for part in parents {
            table = match table.members.iter().find(|(key, _)| key == part).map(|(_, member)| member)? {
                Member::Table(table) => table,
                Member::Value(_) => return None,
            };
        }
        match table.members.iter().find(|(key, _)| key == last).map(|(_, member)| member)? {
            Member::Value(value) => Some(value),
            Member::Table(_) => None,
        }
    }

    fn set(&mut self, path: &[&str], value: toml::Value) {
        let Some((last, parents)) = path.split_last() else {
            return;
        };
        let table = self.at_path_mut(parents);
        match table.members.iter_mut().find(|(key, _)| key == last) {
            Some((_, member)) => *member = Member::Value(value),
            None => table.members.push(((*last).to_owned(), Member::Value(value))),
        }
    }

    /// `HashMap` iteration order.
    fn hashed(&self) -> Vec<&(String, Member)> {
        let mut capacity = 16usize;
        while self.members.len() as f64 > capacity as f64 * 0.75 {
            capacity *= 2;
        }
        let bucket = |key: &str| {
            let hash = crate::blocks::java_hash(key) as u32;
            ((hash ^ (hash >> 16)) as usize) & (capacity - 1)
        };
        let mut order: Vec<(usize, usize)> = self.members.iter().enumerate().map(|(at, (key, _))| (bucket(key), at)).collect();
        order.sort_unstable();
        order.into_iter().map(|(_, at)| &self.members[at]).collect()
    }

    fn write(&self, path: &mut Vec<String>, known: &HashMap<String, Known>, out: &mut String) {
        let depth = path.len();
        let indent = "\t".repeat(depth);
        let order = self.hashed();
        let has_values = order.iter().any(|(_, member)| matches!(member, Member::Value(_)));
        if depth > 0 && has_values {
            out.push('\n');
            out.push_str(&"\t".repeat(depth - 1));
            out.push_str(&format!("[{}]\n", path.join(".")));
        }
        for (key, member) in &order {
            let Member::Value(value) = member else {
                continue;
            };
            path.push(key.clone());
            if let Some(entry) = known.get(&path.join(".")) {
                for line in &entry.comment {
                    out.push_str(&indent);
                    out.push_str(line);
                    out.push('\n');
                }
            }
            path.pop();
            out.push_str(&format!("{indent}{key} = {}\n", render(value)));
        }
        for (key, member) in &order {
            if let Member::Table(table) = member {
                path.push(key.clone());
                table.write(path, known, out);
                path.pop();
            }
        }
    }
}

/// Reads a TOML file into night-config's tables, keys in the order the file gives them.
fn read(text: &str) -> Result<Table, String> {
    let parsed: toml::Table = text.parse().map_err(|error: toml::de::Error| error.to_string())?;
    let mut table = Table::default();
    let mut section: Vec<String> = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') || trimmed.is_empty() {
            continue;
        }
        if let Some(name) = trimmed.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
            section = name.split('.').map(|part| part.trim().trim_matches('"').to_owned()).collect();
            let parts: Vec<&str> = section.iter().map(String::as_str).collect();
            table.at_path_mut(&parts);
            continue;
        }
        let Some((key, _)) = trimmed.split_once('=') else {
            continue;
        };
        let key = key.trim().trim_matches('"');
        let mut path: Vec<&str> = section.iter().map(String::as_str).collect();
        path.push(key);
        let mut lookup = &parsed;
        let mut value = None;
        for (at, part) in path.iter().enumerate() {
            if at + 1 == path.len() {
                value = lookup.get(*part).cloned();
            } else {
                match lookup.get(*part).and_then(toml::Value::as_table) {
                    Some(inner) => lookup = inner,
                    None => break,
                }
            }
        }
        if let Some(value) = value {
            table.set(&path, value);
        }
    }
    Ok(table)
}

/// The file's values after DH read them, the file as DH writes it back, and what DH logged on the way.
pub struct Loaded {
    pub values: toml::Table,
    pub text: String,
    pub logs: Vec<(LogLevel, String)>,
    pub model: Model,
}

/// night-config's tables as DH left them, to change an entry and write the file again (`ConfigEntry.set`, `save`).
pub struct Model {
    table: Table,
    known: HashMap<String, Known>,
    /// Entries DH never writes to the file (`ONLY_IN_GUI`), such as the thread preset.
    hidden: HashMap<String, toml::Value>,
}

/// `Config.Client.threadPresetSetting`'s comment: the entry is not in the file to read it from.
const THREAD_PRESET_COMMENT: &str = "Modifies how many threads Distant Horizons will use. \n\nIncreasing this setting will increase the Distant Generator's speed and LOD loading speed, \nbut will also increase CPU/memory usage and may introduce stuttering. \n\nNote: This is a CPU relative setting. \nIt should put an equal amount of strain on a 2 core CPU as a 64 core CPU.";

/// Where DH registers an entry among the others; the thread preset, which is not in the file, comes first.
pub fn registration_index(path: &str) -> usize {
    if path == "client.threadPresetSetting" {
        return 0;
    }
    ENTRIES.lines().filter(|line| !line.starts_with('#') && !line.is_empty()).position(|line| line == path).map_or(usize::MAX, |at| at + 1)
}

impl Model {
    pub fn get(&self, path: &str) -> Option<&toml::Value> {
        if let Some(value) = self.hidden.get(path) {
            return Some(value);
        }
        let parts: Vec<&str> = path.split('.').collect();
        self.table.get(&parts)
    }

    pub fn set(&mut self, path: &str, value: toml::Value) {
        if !self.known.contains_key(path) {
            self.hidden.insert(path.to_owned(), value);
            return;
        }
        let parts: Vec<&str> = path.split('.').collect();
        self.table.set(&parts, value);
    }

    pub fn render(&self) -> String {
        let mut text = String::new();
        self.table.write(&mut Vec::new(), &self.known, &mut text);
        text
    }

    /// The entry's comment as DH holds it (`getComment().trim()`), from the lines night-config writes.
    pub fn comment(&self, path: &str) -> String {
        if path == "client.threadPresetSetting" {
            return THREAD_PRESET_COMMENT.trim().to_owned();
        }
        let Some(entry) = self.known.get(path) else {
            return String::new();
        };
        let lines: Vec<&str> = entry.comment.iter().skip(1).map(|line| line.strip_prefix("# ").or_else(|| line.strip_prefix('#')).unwrap_or(line)).collect();
        lines.join("\n").trim().to_owned()
    }

    /// The values of DH's entries.
    pub fn values(&self) -> toml::Table {
        let mut values = toml::Table::new();
        for path in ENTRIES.lines().filter(|line| !line.starts_with('#') && !line.is_empty()) {
            let Some(value) = self.get(path) else {
                continue;
            };
            let parts: Vec<&str> = path.split('.').collect();
            let mut current = &mut values;
            for part in &parts[..parts.len() - 1] {
                current = current.entry((*part).to_owned()).or_insert_with(|| toml::Value::Table(toml::Table::new())).as_table_mut().expect("sections are tables");
            }
            current.insert(parts[parts.len() - 1].to_owned(), value.clone());
        }
        values
    }
}

/// `loadFromFile`, then the save: the file's values where DH takes them, its defaults otherwise, a new random server
/// id where there is none, and the whole file written as night-config writes it.
pub fn load(text: Option<&str>, random_server_id: i32) -> Loaded {
    let mut logs = Vec::new();
    let mut table = match text {
        None => Table::default(),
        Some(text) => read(text).unwrap_or_else(|error| {
            logs.push((LogLevel::Warn, format!("Loading file failed because of this expectation:\n{error}")));
            Table::default()
        }),
    };
    if text.is_some() {
        // DH reads the version as an `Integer`; a missing or odd one throws inside a catch that ignores it, and the
        // file counts as current.
        match table.get(&[VERSION_KEY]).and_then(toml::Value::as_integer) {
            None => {}
            Some(version) if version == VERSION => {}
            Some(version) if version > VERSION => logs.push((
                LogLevel::Warn,
                format!("Found config version [{version}] which is newer than current mods config version of [{VERSION}]. You may have downgraded the mod and items may have been moved, you have been warned"),
            )),
            _ => {
                logs.push((LogLevel::Warn, "Distant Horizons config is of an older version, currently there is no config updater... so resetting config".to_owned()));
                table = Table::default();
            }
        }
    }
    let known = known();
    let mut values = toml::Table::new();
    for path in ENTRIES.lines().filter(|line| !line.starts_with('#') && !line.is_empty()) {
        let Some(entry) = known.get(path) else {
            continue;
        };
        let parts: Vec<&str> = path.split('.').collect();
        let default = machine_default(path).unwrap_or_else(|| entry.default.clone());
        let value = match table.get(&parts) {
            None if path == "server.serverId" => toml::Value::Integer(i64::from(random_server_id)),
            None => default,
            Some(found) => accept(path, &default, found).unwrap_or_else(|| {
                logs.push((LogLevel::Warn, format!("BlockBiomeWrapperPair [{path}] had an invalid value when loading the config. Using default value.")));
                default
            }),
        };
        table.set(&parts, value.clone());
        let mut current = &mut values;
        for part in &parts[..parts.len() - 1] {
            current = current.entry((*part).to_owned()).or_insert_with(|| toml::Value::Table(toml::Table::new())).as_table_mut().expect("sections are tables");
        }
        current.insert(parts[parts.len() - 1].to_owned(), value);
    }
    table.set(&[VERSION_KEY], toml::Value::Integer(VERSION));
    let model = Model { table, known, hidden: HashMap::new() };
    Loaded { values, text: model.render(), logs, model }
}

/// Reads, settles and writes the file in `config_dir`.
pub fn load_and_write(config_dir: &Path) -> Loaded {
    let path = config_dir.join(FILE);
    let existing = std::fs::read_to_string(&path).ok();
    let loaded = load(existing.as_deref(), random_id());
    let _ = std::fs::create_dir_all(config_dir);
    let _ = std::fs::write(&path, &loaded.text);
    loaded
}

/// `new Random().nextInt()`.
fn random_id() -> i32 {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_nanos());
    let mixed = (nanos ^ (u128::from(std::process::id()) << 64)).wrapping_mul(0x2545_f491_4f6c_dd1d);
    (mixed >> 64) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The template with this machine's defaults and a given server id: what DH writes for no file.
    fn expected_fresh(server_id: i32) -> String {
        let processors = std::thread::available_parallelism().map_or(1, |count| count.get()) as i64;
        let threads = ((processors as f64 * 0.5).ceil() as i64).clamp(1, processors);
        TEMPLATE
            .lines()
            .map(|line| {
                let trimmed = line.trim_start();
                let indent = &line[..line.len() - trimmed.len()];
                if trimmed.starts_with("serverId = ") {
                    format!("{indent}serverId = {server_id}")
                } else if trimmed.starts_with("numberOfThreads = ") {
                    format!("{indent}numberOfThreads = {threads}")
                } else {
                    line.to_owned()
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
            + "\n"
    }

    #[test]
    fn a_new_file_is_written_as_dh_writes_it() {
        assert_eq!(load(None, 77).text, expected_fresh(77));
    }

    #[test]
    fn keys_from_the_file_go_in_first() {
        let loaded = load(Some("_version = 6\n[server]\nserverId = 12345\n"), 1);
        let server_id = loaded.text.find("serverId = 12345").unwrap();
        let send_keys = loaded.text.find("sendLevelKeys = true").unwrap();
        assert!(server_id < send_keys);
    }

    #[test]
    fn values_are_kept_unclamped_and_enums_named() {
        let loaded = load(Some("_version = 6\n[server]\ngenerationRequestRateLimit = 500\n[common.worldGenerator]\ngeneratorPlan = \"disabled\"\n"), 1);
        assert!(loaded.text.contains("\tgenerationRequestRateLimit = 500\n"));
        assert!(loaded.text.contains("generatorPlan = \"DISABLED\"\n"));
        assert!(loaded.logs.is_empty());
    }

    #[test]
    fn a_file_without_a_version_counts_as_current() {
        let loaded = load(Some("[server]\nserverId = 12345\n"), 1);
        assert!(loaded.text.contains("\tserverId = 12345\n"));
        assert!(loaded.logs.is_empty());
    }

    #[test]
    fn an_old_file_starts_again() {
        let loaded = load(Some("_version = 5\n[server]\nserverId = 3\n"), 9);
        assert!(loaded.text.contains("\tserverId = 9\n"));
        assert_eq!(loaded.logs.len(), 1);
    }
}
