use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::{number, object, read_json};

pub struct Network {
    pub inputs: Vec<PathBuf>,
    pub entries: BTreeMap<String, Vec<String>>,
}

pub fn generate(
    manifest_dir: &Path,
    resources: &Path,
    registries: &Map<String, Value>,
    out: &mut String,
) -> Network {
    let config_path = manifest_dir.join("data/network.toml");
    let config: toml::Table = fs::read_to_string(&config_path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", config_path.display()))
        .parse()
        .unwrap_or_else(|error| panic!("invalid {}: {error}", config_path.display()));
    let synchronized: Vec<String> = config
        .get("synchronized-registries")
        .and_then(toml::Value::as_array)
        .unwrap_or_else(|| panic!("{} lacks synchronized-registries", config_path.display()))
        .iter()
        .map(|name| {
            name.as_str()
                .unwrap_or_else(|| panic!("registry names in {} are text", config_path.display()))
                .to_owned()
        })
        .collect();
    let data = resources.join("data/minecraft");
    let mut entries_by_registry: BTreeMap<String, Vec<String>> = BTreeMap::new();
    writeln!(
        out,
        "pub static SYNCHRONIZED_REGISTRIES: [SynchronizedRegistry; {}] = [",
        synchronized.len()
    )
    .unwrap();
    for name in &synchronized {
        let path = registry_path(name);
        let entries = with_mod_packs(datapack_entries(&data.join(&path), name), &path);
        writeln!(
            out,
            "SynchronizedRegistry {{ name: {name:?}, entries: &{entries:?} }},"
        )
        .unwrap();
        entries_by_registry.insert(name.clone(), entries);
    }
    writeln!(out, "];").unwrap();
    let mut tagged = entries_by_registry.clone();
    for name in config.get("unsynced-world-registries").and_then(toml::Value::as_array).into_iter().flatten() {
        let name = name.as_str().unwrap_or_else(|| panic!("registry names in {} are text", config_path.display()));
        tagged.insert(name.to_owned(), datapack_entries(&data.join(registry_path(name)), name));
    }
    generate_tags(&data.join("tags"), registries, &tagged, out);
    Network {
        inputs: vec![config_path, data],
        entries: entries_by_registry,
    }
}

/// `Registries.elementsDirPath`: a `minecraft` registry's folder is its path, another's is `<namespace>/<path>`.
fn registry_path(name: &str) -> String {
    match name.split_once(':') {
        Some(("minecraft", path)) => path.to_owned(),
        Some((namespace, path)) => format!("{namespace}/{path}"),
        None => panic!("{name} is not a registry identifier"),
    }
}

fn json_files(dir: &Path, prefix: &str, found: &mut Vec<String>) {
    let listing =
        fs::read_dir(dir).unwrap_or_else(|error| panic!("cannot list {}: {error}", dir.display()));
    for entry in listing {
        let path = entry
            .unwrap_or_else(|error| panic!("cannot list {}: {error}", dir.display()))
            .path();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_else(|| panic!("{} has a non UTF-8 name", path.display()))
            .to_owned();
        if path.is_dir() {
            json_files(&path, &format!("{prefix}{name}/"), found);
        } else if let Some(stem) = name.strip_suffix(".json") {
            found.push(format!("{prefix}{stem}"));
        }
    }
}

fn utf16_order(left: &str, right: &str) -> std::cmp::Ordering {
    left.encode_utf16().cmp(right.encode_utf16())
}

pub fn datapack_entries(dir: &Path, registry: &str) -> Vec<String> {
    assert!(
        dir.is_dir(),
        "{registry} has no folder {} in the built-in datapack",
        dir.display()
    );
    let mut files = Vec::new();
    json_files(dir, "", &mut files);
    files.sort_by(|left, right| utf16_order(&format!("{left}.json"), &format!("{right}.json")));
    files
        .into_iter()
        .map(|file| format!("minecraft:{file}"))
        .collect()
}

/// A modpack build's registry, its mods' data packs' entries put in with vanilla's: the game reads every pack's files
/// into one map sorted by file id, path first, then namespace (`Identifier.compareTo`), and registers them in that
/// order. Without the mods' entries, the ids decoded before the data packs load would be vanilla's alone.
pub fn with_mod_packs(vanilla: Vec<String>, folder: &str) -> Vec<String> {
    let Some(modpack) = calcite_vanilla::modpack_dir() else {
        return vanilla;
    };
    let mut files: Vec<(String, String)> =
        vanilla.into_iter().map(|id| ("minecraft".to_owned(), id.strip_prefix("minecraft:").unwrap_or(&id).to_owned())).collect();
    let packs = modpack.join("packs");
    for pack in fs::read_dir(&packs).into_iter().flatten().flatten().filter(|pack| pack.path().is_dir()) {
        for namespace in fs::read_dir(pack.path().join("data")).into_iter().flatten().flatten() {
            let dir = namespace.path().join(folder);
            if !dir.is_dir() {
                continue;
            }
            let name = namespace.file_name().to_string_lossy().into_owned();
            let mut found = Vec::new();
            json_files(&dir, "", &mut found);
            files.extend(found.into_iter().map(|path| (name.clone(), path)));
        }
    }
    files.sort_by(|(left_space, left), (right_space, right)| {
        utf16_order(&format!("{left}.json"), &format!("{right}.json")).then_with(|| left_space.cmp(right_space))
    });
    files.dedup();
    files.into_iter().map(|(namespace, path)| format!("{namespace}:{path}")).collect()
}

/// Where a data pack file of a modpack build is: in the mod pack that has it, else in vanilla's data.
pub fn data_file(resources: &Path, id: &str, folder: &str) -> PathBuf {
    let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id));
    let file = Path::new("data").join(namespace).join(folder).join(format!("{path}.json"));
    let packs = calcite_vanilla::modpack_dir().map(|modpack| modpack.join("packs"));
    packs
        .and_then(|packs| fs::read_dir(packs).ok())
        .into_iter()
        .flatten()
        .flatten()
        .map(|pack| pack.path().join(&file))
        .find(|path| path.is_file())
        .unwrap_or_else(|| resources.join(&file))
}

enum TagEntry {
    Element { id: String, required: bool },
    Tag { id: String, required: bool },
}

pub fn full_id(id: &str) -> String {
    if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    }
}

fn parse_tag_file(path: &Path) -> Vec<TagEntry> {
    let file = read_json(path);
    file.get("values")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("{} has no values list", path.display()))
        .iter()
        .map(|value| {
            let (text, required) = match value {
                Value::String(text) => (text.as_str(), true),
                Value::Object(entry) => (
                    entry
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or_else(|| panic!("{} has an entry without id", path.display())),
                    entry
                        .get("required")
                        .and_then(Value::as_bool)
                        .unwrap_or(true),
                ),
                _ => panic!("{} has an entry that is not text or object", path.display()),
            };
            match text.strip_prefix('#') {
                Some(tag) => TagEntry::Tag {
                    id: full_id(tag),
                    required,
                },
                None => TagEntry::Element {
                    id: full_id(text),
                    required,
                },
            }
        })
        .collect()
}

struct TagResolver<'a> {
    files: &'a HashMap<String, Vec<TagEntry>>,
    ids: &'a HashMap<String, u32>,
    resolved: HashMap<String, Option<Vec<u32>>>,
    visiting: Vec<String>,
}

impl TagResolver<'_> {
    fn resolve(&mut self, tag: &str) -> Option<Vec<u32>> {
        if let Some(done) = self.resolved.get(tag) {
            return done.clone();
        }
        assert!(
            !self.visiting.iter().any(|open| open == tag),
            "tag {tag} references itself"
        );
        let entries = self.files.get(tag)?;
        self.visiting.push(tag.to_owned());
        let mut values: Vec<u32> = Vec::new();
        let mut complete = true;
        for entry in entries {
            let (found, required) = match entry {
                TagEntry::Element { id, required } => {
                    (self.ids.get(id).map(|&id| vec![id]), *required)
                }
                TagEntry::Tag { id, required } => (self.resolve(id), *required),
            };
            match found {
                Some(found) => {
                    for value in found {
                        if !values.contains(&value) {
                            values.push(value);
                        }
                    }
                }
                None if required => complete = false,
                None => {}
            }
        }
        self.visiting.pop();
        let result = complete.then_some(values);
        self.resolved.insert(tag.to_owned(), result.clone());
        result
    }
}

fn generate_tags(
    tags_dir: &Path,
    registries: &Map<String, Value>,
    synchronized: &BTreeMap<String, Vec<String>>,
    out: &mut String,
) {
    let mut networked: BTreeMap<String, HashMap<String, u32>> = BTreeMap::new();
    for (name, entries) in synchronized {
        let ids = entries
            .iter()
            .enumerate()
            .map(|(index, entry)| (entry.clone(), index as u32))
            .collect();
        networked.insert(name.clone(), ids);
    }
    for (name, registry) in registries {
        let entries = object(&object(registry, name)["entries"], name);
        let ids = entries
            .iter()
            .map(|(entry, value)| {
                let id = number(&value["protocol_id"], entry) as u32;
                (entry.clone(), id)
            })
            .collect();
        networked.insert(name.clone(), ids);
    }
    writeln!(out, "pub static TAGS: &[RegistryTags] = &[").unwrap();
    for (registry, ids) in &networked {
        let dir = tags_dir.join(registry_path(registry));
        if !dir.is_dir() {
            continue;
        }
        let mut files = Vec::new();
        json_files(&dir, "", &mut files);
        let nested_registry = |file: &String| {
            let full = format!("{}/{file}", registry_path(registry));
            networked.keys().any(|other| {
                other != registry && full.starts_with(&format!("{}/", registry_path(other)))
            })
        };
        files.retain(|file| !nested_registry(file));
        let parsed: HashMap<String, Vec<TagEntry>> = files
            .iter()
            .map(|file| {
                let entries = parse_tag_file(&dir.join(format!("{file}.json")));
                (format!("minecraft:{file}"), entries)
            })
            .collect();
        let mut resolver = TagResolver {
            files: &parsed,
            ids,
            resolved: HashMap::new(),
            visiting: Vec::new(),
        };
        let mut names: Vec<&String> = parsed.keys().collect();
        names.sort();
        let tags: Vec<String> = names
            .into_iter()
            .filter_map(|name| {
                let values = resolver.resolve(name)?;
                Some(format!("Tag {{ name: {name:?}, entries: &{values:?} }},"))
            })
            .collect();
        if tags.is_empty() {
            continue;
        }
        writeln!(
            out,
            "RegistryTags {{ registry: {registry:?}, tags: &[{}] }},",
            tags.join("")
        )
        .unwrap();
    }
    writeln!(out, "];").unwrap();
}

pub fn serverbound_classes(resources: &Path) -> HashMap<String, String> {
    let dir = resources.join("net/minecraft/network/protocol");
    let mut classes = HashMap::new();
    let states =
        fs::read_dir(&dir).unwrap_or_else(|error| panic!("cannot list {}: {error}", dir.display()));
    for state in states {
        let state = state
            .unwrap_or_else(|error| panic!("cannot list {}: {error}", dir.display()))
            .path();
        if !state.is_dir() {
            continue;
        }
        let files = fs::read_dir(&state)
            .unwrap_or_else(|error| panic!("cannot list {}: {error}", state.display()));
        for file in files {
            let file = file
                .unwrap_or_else(|error| panic!("cannot list {}: {error}", state.display()))
                .path();
            let is_types = file
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with("PacketTypes.java"));
            if is_types {
                read_packet_types(&file, &mut classes);
            }
        }
    }
    classes
}

fn read_packet_types(file: &Path, classes: &mut HashMap<String, String>) {
    let source = fs::read_to_string(file)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", file.display()));
    let flat: String = source.split_whitespace().collect::<Vec<_>>().join(" ");
    for statement in flat.split(';') {
        let Some((declaration, call)) = statement.split_once("= createServerbound(") else {
            continue;
        };
        let name = call
            .trim_start()
            .strip_prefix('"')
            .and_then(|rest| rest.split('"').next())
            .unwrap_or_else(|| panic!("{} has an unreadable packet name", file.display()));
        let class = declaration
            .split("PacketType<")
            .nth(1)
            .and_then(|rest| rest.split('>').next())
            .unwrap_or_else(|| panic!("{} declares {name} without a class", file.display()));
        classes.insert(format!("minecraft:{name}"), class.to_owned());
    }
}
