//! Chunky's files under `config/chunky` (`GsonConfig`, `TaskLoader`, `TaskLogger`, `.chunky.properties`).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use calcite_java::json::{JsonElement, parse_lenient};

/// `GsonConfig.ConfigModel`, with its defaults.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub version: Option<i32>,
    pub language: Option<String>,
    pub continue_on_restart: Option<bool>,
    pub force_load_existing_chunks: Option<bool>,
    pub silent: Option<bool>,
    pub update_interval: Option<i32>,
    pub player_pause_count: Option<i32>,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            version: Some(2),
            language: Some("en".to_owned()),
            continue_on_restart: Some(false),
            force_load_existing_chunks: Some(false),
            silent: Some(false),
            update_interval: Some(1),
            player_pause_count: None,
        }
    }
}

impl Config {
    pub fn language(&self) -> String {
        self.language.as_deref().filter(|code| crate::lang::is_valid(code)).unwrap_or("en").to_owned()
    }

    pub fn continue_on_restart(&self) -> bool {
        self.continue_on_restart.unwrap_or(false)
    }

    pub fn force_load_existing(&self) -> bool {
        self.force_load_existing_chunks.unwrap_or(false)
    }

    pub fn silent(&self) -> bool {
        self.silent.unwrap_or(false)
    }

    pub fn update_interval(&self) -> i32 {
        self.update_interval.unwrap_or(1)
    }

    pub fn player_pause_count(&self) -> i32 {
        self.player_pause_count.unwrap_or(0)
    }

    /// Gson's pretty output of the model, null fields left out.
    pub fn to_json(&self) -> String {
        let mut fields: Vec<String> = Vec::new();
        let mut push = |name: &str, value: Option<String>| {
            if let Some(value) = value {
                fields.push(format!("  \"{name}\": {value}"));
            }
        };
        push("version", self.version.map(|value| value.to_string()));
        push(
            "language",
            self.language.as_ref().map(|value| {
                let mut out = String::new();
                calcite_java::gson::push_string(&mut out, value, true);
                out
            }),
        );
        push("continueOnRestart", self.continue_on_restart.map(|value| value.to_string()));
        push("forceLoadExistingChunks", self.force_load_existing_chunks.map(|value| value.to_string()));
        push("silent", self.silent.map(|value| value.to_string()));
        push("updateInterval", self.update_interval.map(|value| value.to_string()));
        push("playerPauseCount", self.player_pause_count.map(|value| value.to_string()));
        if fields.is_empty() {
            return "{}".to_owned();
        }
        format!("{{\n{}\n}}", fields.join(",\n"))
    }

    /// `Gson.fromJson` into the model: fields the file leaves out keep their defaults; `None` when it does not parse.
    pub fn from_json(text: &str) -> Option<Config> {
        let JsonElement::Object(members) = parse_lenient(text).ok()? else {
            return None;
        };
        let mut config = Config::default();
        for (name, value) in members {
            let int = || match &value {
                JsonElement::Number(text) | JsonElement::String(text) => text.parse::<f64>().ok().map(|number| number as i32),
                _ => None,
            };
            let boolean = || match &value {
                JsonElement::Bool(value) => Some(*value),
                JsonElement::String(text) => Some(text.eq_ignore_ascii_case("true")),
                _ => None,
            };
            match name.as_str() {
                "version" => config.version = int(),
                "language" => config.language = value.as_str().map(str::to_owned),
                "continueOnRestart" => config.continue_on_restart = boolean(),
                "forceLoadExistingChunks" => config.force_load_existing_chunks = boolean(),
                "silent" => config.silent = boolean(),
                "updateInterval" => config.update_interval = int(),
                "playerPauseCount" => config.player_pause_count = int(),
                _ => {}
            }
        }
        Some(config)
    }
}

/// Where Chunky keeps its files.
#[derive(Debug, Clone)]
pub struct Paths {
    /// `config/chunky/config.json`.
    pub config: PathBuf,
    /// `config/chunky`, which on a dedicated server is also the data folder.
    pub dir: PathBuf,
}

impl Paths {
    pub fn under(root: &Path) -> Paths {
        let dir = root.join(calcite_mod_api::config::FOLDER).join("chunky");
        Paths { config: dir.join("config.json"), dir }
    }

    pub fn tasks(&self) -> PathBuf {
        self.dir.join("tasks")
    }

    /// `GsonConfig`'s constructor: read the file, or write the defaults when there is none.
    pub fn load_config(&self) -> Config {
        if self.config.exists() {
            return self.reload(Config::default());
        }
        let config = Config::default();
        let _ = fs::create_dir_all(&self.dir);
        let _ = fs::write(&self.config, config.to_json());
        config
    }

    /// `GsonConfig.reload`: a file that does not parse leaves the config as it was.
    pub fn reload(&self, current: Config) -> Config {
        fs::read_to_string(&self.config).ok().and_then(|text| Config::from_json(&text)).unwrap_or(current)
    }

    /// `.chunky.properties`' `radius-limit`, which a host may set.
    pub fn radius_limit(&self) -> f64 {
        fs::read_to_string(self.dir.join(".chunky.properties"))
            .ok()
            .and_then(|text| properties(&text).get("radius-limit").and_then(|value| crate::input::double(value)))
            .unwrap_or(f64::MAX)
    }
}

/// `Properties.load`, for the plain files Chunky writes: `key=value` lines, comments starting with `#` or `!`.
pub fn properties(text: &str) -> HashMap<String, String> {
    let mut found = HashMap::new();
    for line in text.lines() {
        let line = line.trim_start();
        if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
            continue;
        }
        let split = line.find(['=', ':']).unwrap_or(line.len());
        let key = line[..split].trim_end();
        let value = line.get(split + 1..).unwrap_or_default().trim_start();
        found.insert(key.to_owned(), value.to_owned());
    }
    found
}

/// The keys of a saved task, in the order `TaskLoader.writeTask` writes them.
pub const TASK_KEYS: [&str; 13] = ["world", "owner", "cancelled", "center-x", "center-z", "radius", "radius-z", "shape", "pattern", "csv", "rate-limit", "chunks", "time"];

/// `TaskLoader.reload`: every `.properties` file under the tasks folder, by its world.
pub fn load_tasks(dir: &Path) -> HashMap<String, HashMap<String, String>> {
    let _ = fs::create_dir_all(dir);
    let mut tasks = HashMap::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(folder) = pending.pop() {
        let Ok(entries) = fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else if path.file_name().is_some_and(|name| name.to_string_lossy().ends_with(".properties"))
                && let Ok(bytes) = fs::read(&path)
            {
                let text: String = bytes.iter().map(|&byte| char::from(byte)).collect();
                let task = properties(&text);
                if let Some(world) = task.get("world") {
                    tasks.insert(world.clone(), task);
                }
            }
        }
    }
    tasks
}

/// `TaskLoader.writeTask`: `tasks/<world, ':' as a folder>.properties`.
pub fn write_task(dir: &Path, world: &str, task: &HashMap<String, String>) {
    let mut text = String::new();
    for key in TASK_KEYS {
        if let Some(value) = task.get(key) {
            text.push_str(&format!("{key}={value}\n"));
        }
    }
    let path = dir.join(format!("{}.properties", world.replace(':', "/")));
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(path, text);
}

/// `TaskLogger.write`: a timestamped line in `tasks.log`.
pub fn log_task(dir: &Path, line: &str) {
    use std::io::Write;
    let _ = fs::create_dir_all(dir);
    let timestamp = timestamp();
    if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(dir.join("tasks.log")) {
        let _ = writeln!(file, "[{timestamp}] {line}");
    }
}

/// The local time as `yyyy-MM-dd HH:mm:ss`, in UTC where the zone is unknown.
fn timestamp() -> String {
    let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs()) as i64;
    let days = seconds.div_euclid(86_400);
    let rest = seconds.rem_euclid(86_400);
    let (year, month, day) = civil(days);
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}", rest / 3600, rest / 60 % 60, rest % 60)
}

/// Days since 1970-01-01 as a date (Howard Hinnant's `civil_from_days`).
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_config_is_written_as_gson_writes_it() {
        assert_eq!(
            Config::default().to_json(),
            "{\n  \"version\": 2,\n  \"language\": \"en\",\n  \"continueOnRestart\": false,\n  \"forceLoadExistingChunks\": false,\n  \"silent\": false,\n  \"updateInterval\": 1\n}"
        );
        let read = Config::from_json("{silent: true, playerPauseCount: 2}").unwrap();
        assert!(read.silent() && read.player_pause_count() == 2 && read.update_interval() == 1);
        assert_eq!(civil(0), (1970, 1, 1));
    }
}
