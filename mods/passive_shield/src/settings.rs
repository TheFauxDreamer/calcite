//! `config/serilum/passiveshield.json`, read and written as Collective's `DuskConfigFile` does.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use serde_json::Value;

pub const FILE: &str = "serilum/passiveshield.json";
const NAME: &str = "Passive Shield";
const HEADER: &str = "These settings are easier to change in-game! Mod List -> Passive Shield -> Config";
const ENABLE: &str = "Enable Passive Shield";
const HIDE: &str = "hideShieldWhenNotInUse";
const NEGATED: &str = "passiveShieldPercentageDamageNegated";
const DURABILITY: &str = "passiveShieldTakesDurabilityDamage";
const COMMENTS: [(&str, &str); 4] = [
    (ENABLE, "Whether Passive Shield is enabled. When disabled, none of its features run and its other settings are hidden. Takes effect after a restart."),
    (HIDE, "When enabled, the shield will be hidden unless a player presses right-click."),
    (NEGATED, "The percentage of damage that will be negated when a player is hit while holding a shield that's not held high. min: 0, max: 1"),
    (DURABILITY, "Whether the shield loses durability for the damage it negates, from hits of 3 damage or more."),
];

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub enabled: bool,
    /// The client's setting, kept in the file.
    pub hide_when_not_in_use: bool,
    pub damage_negated: f64,
    pub takes_durability: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { enabled: true, hide_when_not_in_use: true, damage_negated: 0.3333, takes_durability: true }
    }
}

/// `DuskConfigFile.load`: the settings, written back where the original would, and what to log. A file that is not JSON
/// is kept as `passiveshield.json.unreadable`.
pub fn load(path: &Path) -> (Settings, Option<String>) {
    let file = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            let settings = Settings::default();
            let problem = write(path, &settings);
            return (settings, problem);
        }
        Err(error) => return (Settings::default(), Some(format!("[{NAME}] Unable to read {file} ({error}). The default settings are used until it is fixed."))),
    };
    // `readConfigJson` falls back to ISO 8859-1 for a file that is not UTF-8.
    let text = String::from_utf8(bytes).unwrap_or_else(|error| error.into_bytes().into_iter().map(char::from).collect());
    let object = match serde_json::from_str::<Value>(&plain_json(&text)) {
        Ok(Value::Object(object)) => object,
        broken => {
            let reason = broken.err().map_or_else(|| "Not a JSON Object".to_owned(), |error| error.to_string());
            let kept = path.with_file_name(format!("{file}.unreadable"));
            if fs::rename(path, &kept).is_err() {
                return (Settings::default(), Some(format!("[{NAME}] Unable to read {file} ({reason}) and unable to keep a copy of it, so it was left untouched. The default settings are used until it is fixed.")));
            }
            let settings = Settings::default();
            let problem = write(path, &settings);
            return (settings, problem.or_else(|| Some(format!("[{NAME}] Unable to read {file} ({reason}). It was kept as {file}.unreadable and a default config was written."))));
        }
    };
    let mut settings = Settings::default();
    // Turned off, the file is only asked for the switch and stays as it is (`DuskConfigMod.isDisabled`).
    if object.get(ENABLE).map(value_of).and_then(boolean) == Some(false) {
        settings.enabled = false;
        return (settings, None);
    }
    let mut rewrite = object.get("//").and_then(Value::as_str) != Some(HEADER) || object.len() != COMMENTS.len() + 1;
    let mut read = |key: &str, take: &mut dyn FnMut(&Value) -> bool| {
        let fits = object.get(key).is_some_and(|entry| take(value_of(entry)) && nested(entry));
        rewrite |= !fits;
    };
    read(ENABLE, &mut |value| store(&mut settings.enabled, boolean(value)));
    read(HIDE, &mut |value| store(&mut settings.hide_when_not_in_use, boolean(value)));
    read(NEGATED, &mut |value| store(&mut settings.damage_negated, number(value).filter(|number| (0.0..=1.0).contains(number))));
    read(DURABILITY, &mut |value| store(&mut settings.takes_durability, boolean(value)));
    let problem = if rewrite { write(path, &settings) } else { None };
    (settings, problem)
}

fn store<T>(setting: &mut T, value: Option<T>) -> bool {
    match value {
        Some(value) => {
            *setting = value;
            true
        }
        None => false,
    }
}

fn nested(entry: &Value) -> bool {
    entry.get("value").is_some()
}

/// `ConfigFunctions.getEntryValue`: the entry's `value`, or the entry itself in the older flat files.
fn value_of(entry: &Value) -> &Value {
    entry.get("value").unwrap_or(entry)
}

/// Gson's boolean adapter, which reads strings too.
fn boolean(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(value) => Some(*value),
        Value::String(text) => Some(text.eq_ignore_ascii_case("true")),
        _ => None,
    }
}

/// Gson's double adapter, which reads strings too.
fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse().ok().filter(|number: &f64| number.is_finite()),
        _ => None,
    }
}

/// The text without comments and trailing commas, which Collective and Gson's lenient parser let through.
fn plain_json(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut quoted = false;
    while let Some(character) = chars.next() {
        match character {
            '\\' if quoted => {
                out.push(character);
                out.extend(chars.next());
            }
            '"' => {
                quoted = !quoted;
                out.push(character);
            }
            '/' if !quoted && chars.peek() == Some(&'/') => while chars.next_if(|&next| next != '\n').is_some() {},
            '/' if !quoted && chars.peek() == Some(&'*') => {
                chars.next();
                let mut last = ' ';
                for next in chars.by_ref() {
                    if last == '*' && next == '/' {
                        break;
                    }
                    last = next;
                }
            }
            '}' | ']' if !quoted => {
                let end = out.trim_end().len();
                if out[..end].ends_with(',') {
                    out.remove(end - 1);
                }
                out.push(character);
            }
            other => out.push(other),
        }
    }
    out
}

/// The file as Collective writes it: tabs, and each setting with its comment.
pub fn text(settings: &Settings) -> String {
    let negated = calcite_java::double_to_string(settings.damage_negated);
    let values = [settings.enabled.to_string(), settings.hide_when_not_in_use.to_string(), negated, settings.takes_durability.to_string()];
    let mut out = format!("{{\n\t\"//\": \"{HEADER}\"");
    for ((key, comment), value) in COMMENTS.iter().zip(values) {
        out.push_str(&format!(",\n\t\"{key}\": {{\n\t\t\"//\": \"{comment}\",\n\t\t\"value\": {value}\n\t}}"));
    }
    out.push_str("\n}");
    out
}

fn write(path: &Path, settings: &Settings) -> Option<String> {
    let written = path.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::write(path, text(settings)));
    written.err().map(|error| format!("[{NAME}] Unable to save {} ({error}).", path.file_name().unwrap_or_default().to_string_lossy()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn in_folder(name: &str, content: Option<&str>) -> (std::path::PathBuf, Settings, Option<String>) {
        let folder = std::env::temp_dir().join(format!("calcite-passive-shield-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let path = folder.join(FILE);
        if let Some(content) = content {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, content).unwrap();
        }
        let (settings, problem) = load(&path);
        (path, settings, problem)
    }

    #[test]
    fn a_missing_file_is_written_with_the_defaults() {
        let (path, settings, problem) = in_folder("missing", None);
        assert_eq!((settings, problem), (Settings::default(), None));
        assert_eq!(fs::read_to_string(path).unwrap(), text(&Settings::default()));
    }

    #[test]
    fn settings_are_read_and_a_whole_file_is_left_alone() {
        let changed = Settings { damage_negated: 0.5, takes_durability: false, ..Settings::default() };
        let spaced = text(&changed) + "\n\n";
        let (path, settings, _) = in_folder("whole", Some(&spaced));
        assert_eq!(settings, changed);
        assert_eq!(fs::read_to_string(path).unwrap(), spaced);
    }

    #[test]
    fn flat_and_out_of_range_values_are_rewritten() {
        let (path, settings, _) = in_folder("flat", Some("{\n// mine\n\"passiveShieldPercentageDamageNegated\": 1.5, \"passiveShieldTakesDurabilityDamage\": false,\n}"));
        let expected = Settings { takes_durability: false, ..Settings::default() };
        assert_eq!(settings, expected);
        assert_eq!(fs::read_to_string(path).unwrap(), text(&expected));
    }

    #[test]
    fn a_broken_file_is_kept_aside() {
        let (path, settings, problem) = in_folder("broken", Some("{ nope"));
        assert_eq!(settings, Settings::default());
        assert!(problem.unwrap().contains("It was kept as passiveshield.json.unreadable"));
        assert_eq!(fs::read_to_string(path.with_file_name("passiveshield.json.unreadable")).unwrap(), "{ nope");
        assert_eq!(fs::read_to_string(path).unwrap(), text(&Settings::default()));
    }

    #[test]
    fn a_disabled_mod_keeps_its_file() {
        let content = "{\"Enable Passive Shield\": {\"value\": false}, \"passiveShieldPercentageDamageNegated\": {\"value\": 0.9}}";
        let (path, settings, _) = in_folder("disabled", Some(content));
        assert!(!settings.enabled);
        assert_eq!(fs::read_to_string(path).unwrap(), content);
    }
}
