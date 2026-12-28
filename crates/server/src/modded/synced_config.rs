//! The settings files of mods that keep them with Forge Config API Port, a Fabric library: how it writes and corrects
//! them, and how it gives clients the synced ones.

use std::fmt::Write as _;
use std::path::Path;

use toml::{Table, Value};

/// The channel it gives clients the server's settings on (`ConfigFilePayload`).
pub const SYNC: &str = "forgeconfigapiport:config_file";

pub enum Default {
    Flag(bool),
    Int(i64),
    /// A whole number, with the least and the most it may be.
    Within(i64, [i64; 2]),
    Text(&'static str),
    Texts(&'static [&'static str]),
}

/// One setting. `section` is empty for a setting outside any, and a comment may have several lines.
pub struct Entry {
    pub section: &'static str,
    pub comment: &'static str,
    pub key: &'static str,
    pub default: Default,
}

pub fn write(file: &Path, entries: &[Entry], table: &Table) {
    let before = std::fs::read_to_string(file).unwrap_or_default();
    let result = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(file, written(&arranged(entries, &before), table)));
    if let Err(error) = result {
        crate::log::warn(&format!("Couldn't write {}: {error}", file.display()));
    }
}

/// `ConfigFilePayload`: a file's name for the client, and what the file holds.
pub fn payload(file: &str, name: &str, entries: &[Entry], table: &Table) -> Vec<u8> {
    let contents = std::fs::read(file).unwrap_or_else(|_| written(&arranged(entries, ""), table).into_bytes());
    let mut data = Vec::with_capacity(contents.len() + 32);
    calcite_protocol::write_utf(&mut data, name, 32767).expect("the name is short");
    calcite_protocol::write_varint(&mut data, contents.len() as i32);
    data.extend_from_slice(&contents);
    data
}

/// What each present mod's synced file tells a joining client, in the order of `ConfigSync.syncAllConfigs`' hash map.
pub fn synced() -> Vec<fn() -> Vec<u8>> {
    let mut files: Vec<fn() -> Vec<u8>> = Vec::new();
    if super::sit::present() {
        files.push(super::sit::synced);
    }
    if super::aether::present() {
        files.push(super::aether::config::synced);
    }
    files
}

impl Entry {
    fn initial(&self) -> Value {
        match self.default {
            Default::Flag(flag) => Value::Boolean(flag),
            Default::Int(int) | Default::Within(int, _) => Value::Integer(int),
            Default::Text(text) => Value::String(text.to_owned()),
            Default::Texts(texts) => Value::Array(texts.iter().map(|text| Value::String((*text).to_owned())).collect()),
        }
    }

    fn takes(&self, value: &Value) -> bool {
        match self.default {
            Default::Flag(_) => value.is_bool(),
            Default::Int(_) => value.is_integer(),
            Default::Within(_, [least, most]) => number(value).is_some_and(|value| (least as f64..=most as f64).contains(&value)),
            Default::Text(_) => value.is_str(),
            Default::Texts(_) => value.as_array().is_some_and(|list| list.iter().all(Value::is_str)),
        }
    }

    /// `ValueSpec.correct`: a number past its range becomes the nearest in it, and anything else that doesn't fit the
    /// setting's own value.
    fn corrected(&self, found: Option<&Value>) -> Value {
        match (&self.default, found.and_then(number)) {
            (Default::Within(_, [least, _]), Some(value)) if value < *least as f64 => Value::Integer(*least),
            (Default::Within(_, [_, most]), Some(value)) if value > *most as f64 => Value::Integer(*most),
            _ => self.initial(),
        }
    }
}

/// A number, whole or not: `Range.test` takes both.
pub fn number(value: &Value) -> Option<f64> {
    value.as_float().or_else(|| value.as_integer().map(|value| value as f64))
}

/// The settings of a section, or those outside any for an empty name.
fn section<'a>(table: &'a Table, name: &str) -> Option<&'a Table> {
    if name.is_empty() { Some(table) } else { table.get(name)?.as_table() }
}

/// `ModConfigSpec.correct`: every setting, from the file where it has a fitting one; and whether the file had them all,
/// and nothing else.
pub fn complete(entries: &[Entry], read: &Table) -> (Table, bool) {
    let mut table = Table::new();
    let known = |section: &str, key: &str| entries.iter().any(|entry| entry.section == section && entry.key == key);
    let mut whole = read.iter().all(|(name, value)| match value {
        Value::Table(section) if entries.iter().any(|entry| entry.section == name) => section.keys().all(|key| known(name, key)),
        _ => known("", name),
    });
    for entry in entries {
        let found = section(read, entry.section).and_then(|section| section.get(entry.key));
        let fits = found.is_some_and(|value| entry.takes(value));
        whole &= fits;
        let value = found.filter(|_| fits).cloned().unwrap_or_else(|| entry.corrected(found));
        if entry.section.is_empty() {
            table.insert(entry.key.to_owned(), value);
        } else if let Value::Table(section) = table.entry(entry.section).or_insert_with(|| Value::Table(Table::new())) {
            section.insert(entry.key.to_owned(), value);
        }
    }
    (table, whole)
}

/// Whether the file's comments are the settings' own, and its sections have none. A comment after a value belongs to it.
pub fn commented(entries: &[Entry], text: &str) -> bool {
    let mut section = String::new();
    let mut comment: Vec<&str> = Vec::new();
    for line in text.lines().map(str::trim_start) {
        if let Some(more) = line.strip_prefix('#') {
            comment.push(more);
            continue;
        }
        let mut quote = None;
        let after = line.char_indices().find(|&(_, letter)| {
            match quote {
                Some(open) if open == letter => quote = None,
                None if letter == '"' || letter == '\'' => quote = Some(letter),
                _ => {}
            }
            quote.is_none() && letter == '#'
        });
        let (line, after) = after.map_or((line, None), |(at, _)| (&line[..at], Some(&line[at + 1..])));
        comment.extend(after);
        let own = if let Some(name) = line.trim().strip_prefix('[').and_then(|name| name.strip_suffix(']')) {
            section = bare(name);
            ""
        } else if let Some((key, _)) = line.split_once('=') {
            let key = bare(key);
            entries.iter().find(|entry| entry.section == section && entry.key == key).map_or("", |entry| entry.comment)
        } else {
            continue;
        };
        let found = comment.join("\n");
        if found != own && !(found.trim().is_empty() && own.trim().is_empty()) {
            return false;
        }
        comment.clear();
    }
    true
}

fn bare(name: &str) -> String {
    name.trim().trim_matches('"').to_owned()
}

/// The settings in the order the file keeps: those it had stay where they were, and the rest follow in their own order.
pub fn arranged<'a>(entries: &'a [Entry], before: &str) -> Vec<&'a Entry> {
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

pub fn written(entries: &[&Entry], table: &Table) -> String {
    let mut out = String::new();
    let mut last = "";
    for entry in entries {
        if entry.section != last {
            if !out.is_empty() {
                out.push('\n');
            }
            last = entry.section;
            let _ = writeln!(out, "[{}]", if last.contains(' ') { quoted(last) } else { last.to_owned() });
        }
        let indent = if last.is_empty() { "" } else { "\t" };
        for line in entry.comment.lines() {
            let _ = writeln!(out, "{indent}#{line}");
        }
        let bare = entry.key.chars().all(|letter| letter.is_ascii_alphanumeric() || letter == '_' || letter == '-');
        let key = if bare { entry.key.to_owned() } else { quoted(entry.key) };
        let value = section(table, entry.section).and_then(|section| section.get(entry.key)).cloned().unwrap_or_else(|| entry.initial());
        let _ = writeln!(out, "{indent}{key} = {value}");
    }
    out
}

fn quoted(name: &str) -> String {
    format!("\"{name}\"")
}

pub fn read(file: &Path, entries: &[Entry]) -> Table {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let found = match text.parse::<Table>() {
        Ok(table) => Some(table),
        Err(error) => {
            crate::log::warn(&format!("Couldn't read {}: {error}", file.display()));
            None
        }
    };
    let (table, whole) = complete(entries, found.as_ref().unwrap_or(&Table::new()));
    if !whole || !commented(entries, &text) {
        write(file, entries, &table);
    }
    table
}
