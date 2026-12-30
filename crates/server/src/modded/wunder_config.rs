//! WunderLib's config files (`de.ambertation.wunderlib.configs.ConfigFile`), `config/<mod>/<name>.json`: read once at
//! startup. Values a file lacks get their defaults and are written into it.

use std::path::{Path, PathBuf};

use calcite_java::float_to_string;
use calcite_java::gson::push_string;
use calcite_java::json::{JsonElement, parse_lenient};

type Members = Vec<(String, JsonElement)>;

pub struct ConfigFile {
    path: PathBuf,
    version: &'static str,
    root: Members,
    modified: bool,
}

pub fn number(value: f32) -> JsonElement {
    JsonElement::Number(float_to_string(value))
}

fn number_text(value: &JsonElement) -> Option<&str> {
    match value {
        JsonElement::Number(text) | JsonElement::String(text) => Some(text.trim()),
        _ => None,
    }
}

pub fn flag_of(value: &JsonElement) -> Option<bool> {
    match value {
        JsonElement::Bool(flag) => Some(*flag),
        JsonElement::String(text) => Some(text.eq_ignore_ascii_case("true")),
        _ => None,
    }
}

pub fn float_of(value: &JsonElement) -> Option<f32> {
    number_text(value)?.parse::<f32>().ok()
}

pub fn int_of(value: &JsonElement) -> Option<i32> {
    let text = number_text(value)?;
    text.parse().ok().or_else(|| text.parse::<f64>().ok().map(|number| number as i32))
}

fn member<'m>(members: &'m mut Members, key: &str) -> &'m mut JsonElement {
    let index = members.iter().position(|(name, _)| name == key).unwrap_or_else(|| {
        members.push((key.to_owned(), JsonElement::Object(Vec::new())));
        members.len() - 1
    });
    &mut members[index].1
}

/// The text of a value in a config file, for `ConfigsImpl.valueEquals`.
pub fn stored_value(root: &Path, folder: &str, name: &str, (path, key): (&str, &str)) -> Option<String> {
    let text = std::fs::read_to_string(root.join("config").join(folder).join(format!("{name}.json"))).ok()?;
    let mut found = &parse_lenient(&text).ok()?;
    for part in path.split('.').chain([key]) {
        found = found.get(part)?;
    }
    match found {
        JsonElement::Bool(flag) => Some(flag.to_string()),
        JsonElement::Number(text) | JsonElement::String(text) => Some(text.clone()),
        _ => None,
    }
}

fn write_pretty(out: &mut String, value: &JsonElement, depth: usize) {
    let line = |out: &mut String, depth: usize| {
        out.push('\n');
        out.push_str(&"  ".repeat(depth));
    };
    match value {
        JsonElement::Null => out.push_str("null"),
        JsonElement::Bool(flag) => out.push_str(&flag.to_string()),
        JsonElement::Number(text) => out.push_str(text),
        JsonElement::String(text) => push_string(out, text, true),
        JsonElement::Array(elements) if elements.is_empty() => out.push_str("[]"),
        JsonElement::Object(members) if members.is_empty() => out.push_str("{}"),
        JsonElement::Array(elements) => {
            out.push('[');
            for (index, element) in elements.iter().enumerate() {
                out.push_str(if index == 0 { "" } else { "," });
                line(out, depth + 1);
                write_pretty(out, element, depth + 1);
            }
            line(out, depth);
            out.push(']');
        }
        JsonElement::Object(members) => {
            out.push('{');
            for (index, (key, member)) in members.iter().enumerate() {
                out.push_str(if index == 0 { "" } else { "," });
                line(out, depth + 1);
                push_string(out, key, true);
                out.push_str(": ");
                write_pretty(out, member, depth + 1);
            }
            line(out, depth);
            out.push('}');
        }
    }
}

/// As Gson writes a file by itself.
pub fn pretty(value: &JsonElement) -> String {
    let mut text = String::new();
    write_pretty(&mut text, value, 0);
    text
}

impl ConfigFile {
    /// Reads `config/<folder>/<name>.json` under a server's folder. `version` is the mod's.
    pub fn load(root: &Path, folder: &str, name: &str, version: &'static str) -> ConfigFile {
        let path = root.join("config").join(folder).join(format!("{name}.json"));
        let read = match std::fs::read(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            read => {
                let parsed = read.map_err(|error| error.to_string()).and_then(|bytes| parse_lenient(&String::from_utf8_lossy(&bytes)).map_err(|error| error.syntax_exception()));
                match parsed {
                    Ok(JsonElement::Object(members)) => Some(members),
                    Ok(other) => {
                        crate::log::error(&format!("Unable to open Config File at '{}': it holds {other}", path.display()));
                        None
                    }
                    Err(error) => {
                        crate::log::error(&format!("Unable to open Config File at '{}': {error}", path.display()));
                        None
                    }
                }
            }
        };
        let new = || vec![("create_version".to_owned(), JsonElement::String(version.to_owned()))];
        ConfigFile { path, version, root: read.unwrap_or_else(new), modified: false }
    }

    /// The value at a dotted path, which gets its default if the file has none. A value of the wrong kind counts as the
    /// default and stays in the file.
    pub fn value<T>(&mut self, path: &str, key: &str, default: JsonElement, read: impl Fn(&JsonElement) -> Option<T>) -> T {
        let mut members = &mut self.root;
        for part in path.split('.') {
            let inner = member(members, part);
            if inner.members().is_none() {
                return read(&default).expect("a default is of its own kind");
            }
            let JsonElement::Object(found) = inner else { unreachable!("only objects have members") };
            members = found;
        }
        if !members.iter().any(|(name, _)| name == key) {
            members.push((key.to_owned(), default.clone()));
            self.modified = true;
        }
        let stored = members.iter().find(|(name, _)| name == key).and_then(|(_, value)| read(value));
        stored.unwrap_or_else(|| {
            crate::log::error(&format!("'{path}.{key}' in Config File '{}' can not be read, so its default is used", self.path.display()));
            read(&default).expect("a default is of its own kind")
        })
    }

    pub fn flag(&mut self, path: &str, key: &str, default: bool) -> bool {
        self.value(path, key, JsonElement::Bool(default), flag_of)
    }

    pub fn int(&mut self, path: &str, key: &str, default: i32, [min, max]: [i32; 2]) -> i32 {
        self.value(path, key, JsonElement::Number(default.to_string()), int_of).clamp(min, max)
    }

    /// Writes the file if reading it added anything.
    pub fn save(mut self) {
        if !self.modified {
            return;
        }
        let version = JsonElement::String(self.version.to_owned());
        JsonElement::insert(&mut self.root, "modify_version".to_owned(), version);
        let text = pretty(&JsonElement::Object(self.root));
        let written = self.path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&self.path, text));
        if let Err(error) = written {
            crate::log::error(&format!("Unable to store Config File at '{}': {error}", self.path.display()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_gets_the_values_it_lacks_and_keeps_its_own() {
        let root = std::env::temp_dir().join(format!("calcite-wunder-config-{}", std::process::id()));
        let path = root.join("config/mod/generator.json");
        std::fs::create_dir_all(path.parent().expect("the file is in a folder")).expect("writable");
        std::fs::write(&path, r#"{"b": {"on": false, "own": [1, 2.50]}}"#).expect("writable");
        let mut config = ConfigFile::load(&root, "mod", "generator", "1.2");
        assert!(!config.flag("b", "on", true));
        assert_eq!(config.int("b.c", "size", 7, [1, 5]), 5);
        config.save();
        let written = std::fs::read_to_string(&path).expect("the file is there");
        let expected = "{\n  \"b\": {\n    \"on\": false,\n    \"own\": [\n      1,\n      2.50\n    ],\n    \"c\": {\n      \"size\": 7\n    }\n  },\n  \"modify_version\": \"1.2\"\n}";
        assert_eq!(written, expected);
        std::fs::remove_dir_all(&root).expect("removable");
    }
}
