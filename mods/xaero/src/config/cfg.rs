//! The `.cfg` files (`AConfigCfgSerializer`, `ConfigIO`, `LargeConfigValueIOCodec`): one `id = value` line per option
//! holding a value, a header on profiles, and large values in a file of their own beside the config.

use std::fs;
use std::path::{Path, PathBuf};

use super::value::thrown_text;
use super::{Config, Options, Value};
use crate::Journal;
use calcite_mod_api::LogLevel;

/// How profile files start (`ConfigProfileCfgSerializer`).
fn profile_header(config_type: &str, id: &str) -> String {
    format!("############\n## {config_type} Profile \"{id}\"\n##\n\n")
}

/// Where a large option's value lives: `<option id>/<config file name><extension>` beside the config
/// (`ConfigIOUtils.getLargeValueFilePath`).
fn large_value_path(config_file: &Path, option: &str, extension: &str) -> PathBuf {
    let name = config_file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    config_file.with_file_name(option).join(format!("{name}{extension}"))
}

/// What the line of a large option says, its value being elsewhere.
fn large_value_note(option: &str) -> String {
    format!("This option's value is saved to sub-folder \"{option}\".")
}

/// The id a config read from `file` gets: its name without any extension (`ConfigIO.load`).
pub fn debug_id(file: &Path) -> String {
    let mut id = file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    while let Some(dot) = id.rfind('.')
        && dot > 0
    {
        id.truncate(dot);
    }
    id
}

/// `AConfigCfgSerializer.serialize` (with `ConfigProfileCfgSerializer`'s header for a profile): the file's text. Large
/// values are written to their own files on the way. `None` where encoding a value throws, which leaves the save
/// unfinished.
pub fn serialize(config: &Config, options: &Options, file: &Path, config_type: Option<&str>, journal: &mut Journal) -> Option<String> {
    let mut out = match (config_type, &config.profile_id) {
        (Some(config_type), Some(id)) => profile_header(config_type, id),
        _ => String::new(),
    };
    for id in config.used() {
        let Some(option) = options.get(id) else {
            continue;
        };
        let text = match config.failed(id) {
            Some(text) => text.to_owned(),
            None => {
                let value = config.get(id)?;
                if !option.save_default && value.same(&option.default) {
                    continue;
                }
                let encoded = option.kind.encode_text(value).ok()?;
                match option.kind.large_extension() {
                    Some(extension) => {
                        write_large_value(&large_value_path(file, id, extension), &encoded, journal);
                        large_value_note(id)
                    }
                    None => encoded,
                }
            }
        };
        out.push_str(&format!("{id} = {text}\n"));
    }
    Some(out)
}

/// `LargeConfigValueIOCodec.saveValueToFile`.
fn write_large_value(path: &Path, text: &str, journal: &mut Journal) {
    if let Some(parent) = path.parent()
        && let Err(error) = fs::create_dir_all(parent)
    {
        journal.push((LogLevel::Error, format!("Failed to save config value to {}: {error}", path.display())));
        return;
    }
    if let Err(error) = fs::write(path, text) {
        journal.push((LogLevel::Error, format!("Failed to save config value to {}: {error}", path.display())));
    }
}

/// `AConfigCfgSerializer.deserialize`: a config with the defaults it starts with, then every line it can read.
pub fn deserialize(text: &str, options: &Options, allow_null: bool, id: Option<&str>, file: &Path, journal: &mut Journal) -> Config {
    let debug_id = debug_id(file);
    let mut config = match id {
        Some(id) => Config::profile(id, options, allow_null),
        None => Config::new(options, allow_null),
    };
    for line in text.lines() {
        let line = line.trim_matches(|character: char| character <= ' ');
        if line.starts_with('#') {
            continue;
        }
        let Some(equals) = line.find('=') else {
            continue;
        };
        let option_id = line[..equals].trim_matches(|character: char| character <= ' ');
        let Some(option) = options.get(option_id) else {
            journal.push((LogLevel::Warn, format!("Unknown option id {option_id} in config {debug_id}! Skipping.")));
            continue;
        };
        let text = line[equals + 1..].trim_matches(|character: char| character <= ' ');
        let decoded = match option.kind.large_extension() {
            Some(extension) => read_large_value(&large_value_path(file, option.id, extension), journal).map_or(Ok(None), |stored| decode_large(option.kind, &stored, file, option.id, extension, journal)),
            None => option.kind.decode_text(text),
        };
        let thrown = match decoded {
            Ok(Some(value)) => match config.set(option, Some(value)) {
                Ok(_) => continue,
                Err(invalid) => Some(invalid.0),
            },
            Ok(None) => {
                journal.push((LogLevel::Warn, format!("Unknown value in config {debug_id} for option {}! Skipping.", option.id)));
                config.add_failed(option, text);
                continue;
            }
            Err(thrown) => thrown,
        };
        journal.push((
            LogLevel::Warn,
            format!("Error parsing config option value in config {debug_id}! {} = {text} Message: {}", option.id, thrown_text(&thrown)),
        ));
        config.add_failed(option, text);
    }
    config
}

/// `LargeConfigValueIOCodec.loadValueFromFile`: the file's lines joined with newlines, or nothing when it is missing.
fn read_large_value(path: &Path, journal: &mut Journal) -> Option<String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(error) => {
            journal.push((LogLevel::Error, format!("Failed to load config value from file {}. Try restarting your computer. {error}", path.display())));
            return None;
        }
    };
    Some(text.lines().collect::<Vec<_>>().join("\n"))
}

/// A large value read from its file. One that does not decode is moved aside and taken as missing.
fn decode_large(kind: super::Kind, stored: &str, file: &Path, option: &str, extension: &str, journal: &mut Journal) -> Result<Option<Value>, super::Thrown> {
    match kind.decode_text(stored) {
        Ok(value) => Ok(value),
        Err(_) => {
            let path = large_value_path(file, option, extension);
            journal.push((LogLevel::Error, format!("Error trying to decode data loaded from file {}! It's likely corrupt. Resolving...", path.display())));
            journal.push((LogLevel::Info, format!("Attempting to back up file {}", path.display())));
            match backup_move(&path) {
                Ok(backup) => journal.push((LogLevel::Error, format!("The broken file was backed up to {} and ignored.", backup.display()))),
                Err(error) => journal.push((LogLevel::Error, format!("Failed to back up {}: {error}", path.display()))),
            }
            Ok(None)
        }
    }
}

/// `IOUtils.quickFileBackupMove`: the file moves to the first free `<name>.backup<n>`.
pub fn backup_move(file: &Path) -> std::io::Result<PathBuf> {
    let name = file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let mut number = 0;
    loop {
        let backup = file.with_file_name(format!("{name}.backup{number}"));
        if !backup.exists() {
            fs::rename(file, &backup)?;
            return Ok(backup);
        }
        number += 1;
    }
}

/// `ConfigIO.load`: the config in `file`, or nothing when there is no such file.
pub fn load(file: &Path, options: &Options, allow_null: bool, profile: bool, journal: &mut Journal) -> Option<Config> {
    let bytes = fs::read(file).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let joined: String = text.lines().map(|line| format!("{line}\n")).collect();
    let id = debug_id(file);
    Some(deserialize(&joined, options, allow_null, profile.then_some(id.as_str()), file, journal))
}

/// `ConfigIO.save`: through a temporary file, which is left empty when a value cannot be encoded. Large values the
/// config no longer holds lose their files.
pub fn save(config: &mut Config, options: &Options, file: &Path, config_type: Option<&str>, journal: &mut Journal) {
    let name = file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let temp = file.with_file_name(format!("{name}.temp"));
    if let Err(error) = fs::write(&temp, "") {
        journal.push((LogLevel::Error, format!("Failed to save config {name}! {error}")));
        return;
    }
    let Some(text) = serialize(config, options, file, config_type, journal) else {
        return;
    };
    if let Err(error) = fs::write(&temp, text).and_then(|()| fs::rename(&temp, file)) {
        journal.push((LogLevel::Error, format!("Failed to save config {name}! {error}")));
        return;
    }
    for option in config.removed_large().to_vec() {
        if let Some(extension) = options.get(option).and_then(|option| option.kind.large_extension()) {
            delete_large_value(&large_value_path(file, option, extension), journal);
        }
    }
    config.saved();
}

fn delete_large_value(path: &Path, journal: &mut Journal) {
    if path.exists()
        && let Err(error) = fs::remove_file(path)
    {
        journal.push((LogLevel::Error, format!("Failed to delete large value file {} {error}", path.display())));
    }
}

/// `ConfigIO.delete`: the config's file and its large values' files.
pub fn delete(config: &Config, options: &Options, file: &Path, journal: &mut Journal) {
    for option in config.used() {
        if let Some(extension) = options.get(option).and_then(|option| option.kind.large_extension()) {
            delete_large_value(&large_value_path(file, option, extension), journal);
        }
    }
    if fs::remove_file(file).is_err() {
        journal.push((LogLevel::Error, format!("Failed to delete config profile {}.", file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default())));
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Kind, OptionDef, profiled_builtins};
    use super::*;

    fn options() -> Options {
        let mut options = Options::default();
        for option in profiled_builtins() {
            options.register(option);
        }
        options.register(OptionDef::boolean("radar", true).build());
        options.register(OptionDef::range("zoom", 1, 1, 6).build());
        options.register(OptionDef::plain("dims", Kind::IdSet, Value::IdSet(Vec::new())).build());
        options
    }

    #[test]
    fn profiles_read_and_write_as_the_original_does() {
        let options = options();
        let mut journal = Journal::new();
        let text = "############\n## Server Config Profile \"p\"\n##\n\nprofile_name = Mine\nzoom = 9\nradar = false\nnope = 1\ndims = [the_nether]\n";
        let file = Path::new("/nowhere/p.cfg");
        let config = deserialize(text, &options, true, Some("p"), file, &mut journal);
        assert_eq!(
            journal.iter().map(|(_, line)| line.as_str()).collect::<Vec<_>>(),
            vec![
                "Error parsing config option value in config p! zoom = 9 Message: The provided value is not valid for option zoom",
                "Unknown option id nope in config p! Skipping.",
            ]
        );
        let written = serialize(&config, &options, file, Some("Server Config"), &mut journal).unwrap();
        assert_eq!(written, "############\n## Server Config Profile \"p\"\n##\n\nprofile_name = Mine\nzoom = 9\nradar = false\ndims = [minecraft:the_nether]\n");
    }

    #[test]
    fn ids_lose_every_extension() {
        assert_eq!(debug_id(Path::new("a/my.profile.cfg")), "my");
        assert_eq!(debug_id(Path::new(".hidden.cfg")), ".hidden");
    }
}
