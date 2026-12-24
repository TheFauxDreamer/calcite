use std::collections::{HashMap, HashSet};
use std::fmt;

use calcite_codec::json;
use calcite_data::identifier;
use calcite_java::json::{JsonElement, parse_strict_all};
use calcite_java::{grown_capacity, hash_map_order, hash_map_order_in, identifier_hash};

use super::config::PACKS;
use super::resources::{Resource, Resources};
use crate::log;

const STATE_EXCEPTION: &str = "java.lang.IllegalStateException";
const DEPENDENCY_SET_CAPACITY: usize = 4;

#[derive(Debug, Clone)]
pub struct Entry {
    id: String,
    tag: bool,
    required: bool,
}

impl fmt::Display for Entry {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mark = if self.tag { "#" } else { "" };
        let optional = if self.required { "" } else { "?" };
        write!(formatter, "{mark}{}{optional}", self.id)
    }
}

#[derive(Debug, Clone)]
pub struct Sourced {
    entry: Entry,
    source: String,
}

impl fmt::Display for Sourced {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} (from {})", self.entry, self.source)
    }
}

pub type TagBuilders = Vec<(String, Vec<Sourced>)>;

pub fn tags_dir(registry: &str) -> String {
    match registry.split_once(':') {
        Some((identifier::DEFAULT_NAMESPACE, path)) => format!("{}/{path}", PACKS.tag_folder),
        Some((namespace, path)) => format!("{}/{namespace}/{path}", PACKS.tag_folder),
        None => format!("{}/{registry}", PACKS.tag_folder),
    }
}

pub fn load_tags(resources: &Resources, folder: &str, thread: &str) -> TagBuilders {
    let (builders, errors) = read_tags(resources, folder, thread);
    for error in errors {
        log::error_from(thread, &error);
    }
    builders
}

pub fn read_tags(resources: &Resources, folder: &str, thread: &str) -> (TagBuilders, Vec<String>) {
    let mut builders: TagBuilders = Vec::new();
    let mut errors = Vec::new();
    let stacks: Vec<_> = resources
        .list_stacks(folder, &PACKS.tag_suffix, thread)
        .into_iter()
        .filter_map(|(location, stack)| Some((location.strip(folder, &PACKS.tag_suffix)?, location, stack)))
        .collect();
    let read: Vec<_> = stacks.iter().flat_map(|(_, _, stack)| stack).map(Resource::read).collect();
    let texts: Vec<&str> = read.iter().map(|text| text.as_deref().unwrap_or_default()).collect();
    let mut jsons = read.iter().zip(parse_strict_all(&texts));
    for (id, location, stack) in &stacks {
        for resource in stack {
            let (text, json) = jsons.next().expect("every listed tag file was read");
            let parsed = match text {
                Err(error) => Err(format!("java.io.IOException: {error}")),
                Ok(_) => json.map_err(|error| format!("{}\nCaused by: {}", error.syntax_exception(), error.cause())),
            };
            let file = match parsed {
                Ok(json) => {
                    let index = match builders.iter().position(|(known, _)| known == id) {
                        Some(index) => index,
                        None => {
                            builders.push((id.clone(), Vec::new()));
                            builders.len() - 1
                        }
                    };
                    tag_file(&json).map(|file| (index, file)).map_err(|message| format!("{STATE_EXCEPTION}: {message}"))
                }
                Err(exception) => Err(exception),
            };
            match file {
                Ok((index, (entries, replace))) => {
                    let contents = &mut builders[index].1;
                    if replace {
                        contents.clear();
                    }
                    contents.extend(entries.into_iter().map(|entry| Sourced {
                        entry,
                        source: resource.pack.clone(),
                    }));
                }
                Err(exception) => errors.push(format!(
                    "Couldn't read tag list {id} from {location} in data pack {}\n{exception}",
                    resource.pack
                )),
            }
        }
    }
    (builders, errors)
}

/// Where Fabric API looks for a registry's tag alias groups (`TagAliasLoader.getDirectory`).
fn alias_dir(registry: &str) -> String {
    match registry.split_once(':') {
        Some((namespace, path)) if namespace != identifier::DEFAULT_NAMESPACE => format!("fabric/tag_alias/{namespace}/{path}"),
        Some((_, path)) => format!("fabric/tag_alias/{path}"),
        None => format!("fabric/tag_alias/{registry}"),
    }
}

/// A tag key as `TagKey.codec` reads it: an identifier, `minecraft:` when it names no namespace.
fn tag_key(text: &str) -> Option<String> {
    let (namespace, path) = text.split_once(':').unwrap_or((identifier::DEFAULT_NAMESPACE, text));
    let valid_namespace = namespace.bytes().all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' | b'.'));
    let valid_path = path.bytes().all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' | b'.' | b'/'));
    (valid_namespace && valid_path).then(|| format!("{namespace}:{path}"))
}

/// Fabric API's tag alias groups, in a modpack build, which stands in for a server with Fabric API: each file in
/// `data/<namespace>/fabric/tag_alias/<registry>/` names tags that become one, every tag in a group getting all of their
/// entries (`TagAliasLoader`, then `MappedRegistryMixin.fabric_applyPendingTagAliases`). Groups that share a tag join.
/// A tag no pack defines is made, empty, first. Tags that include an aliased tag keep what it held before.
///
/// Fabric keeps a group's entries in an identity hash set, so their order changes from run to run; here they come in
/// the order of the group's tags.
pub fn apply_tag_aliases<T: Clone + PartialEq>(resources: &Resources, registry: &str, built: &mut HashMap<String, Vec<T>>, thread: &str) {
    if !calcite_data::modpack_build() {
        return;
    }
    let folder = alias_dir(registry);
    let mut groups: Vec<Vec<String>> = Vec::new();
    for (location, resource) in resources.list(&folder, &PACKS.json_suffix, thread) {
        let Some(group_id) = location.strip(&folder, &PACKS.json_suffix) else {
            continue;
        };
        let parsed = resource.read().ok().and_then(|text| calcite_java::json::parse_strict(&text).ok());
        let tags = parsed.and_then(|json| match json.get("tags") {
            Some(JsonElement::Array(list)) => list.iter().map(|tag| tag.as_str().and_then(tag_key)).collect::<Option<Vec<String>>>(),
            _ => None,
        });
        let Some(tags) = tags else {
            log::error_from(thread, &format!("[Fabric] Couldn't parse tag alias group file '{group_id}' from '{location}'"));
            continue;
        };
        let mut group: Vec<String> = Vec::new();
        for tag in tags {
            if !group.contains(&tag) {
                group.push(tag);
            }
        }
        let joined: Vec<usize> = (0..groups.len()).filter(|index| groups[*index].iter().any(|tag| group.contains(tag))).collect();
        for index in joined.into_iter().rev() {
            for tag in groups.remove(index) {
                if !group.contains(&tag) {
                    group.push(tag);
                }
            }
        }
        groups.push(group);
    }
    for group in groups.into_iter().filter(|group| group.len() > 1) {
        let mut entries: Vec<T> = Vec::new();
        for tag in &group {
            match built.get(tag) {
                Some(values) => {
                    for value in values {
                        if !entries.contains(value) {
                            entries.push(value.clone());
                        }
                    }
                }
                None => {
                    log::info_from(thread, &format!("[Fabric] Creating a new empty tag {tag} for unknown tag used in a tag alias group in {registry}"));
                    built.insert(tag.clone(), Vec::new());
                }
            }
        }
        for tag in group {
            built.insert(tag, entries.clone());
        }
    }
}

pub fn required_elements(builders: &TagBuilders) -> impl Iterator<Item = &str> {
    builders
        .iter()
        .flat_map(|(_, entries)| entries)
        .filter(|sourced| sourced.entry.required && !sourced.entry.tag)
        .map(|sourced| sourced.entry.id.as_str())
}

fn tag_file(input: &JsonElement) -> Result<(Vec<Entry>, bool), String> {
    let fields = json::map(input).into_result()?;
    let values = json::get(fields, "values").ok_or_else(|| format!("No key values in MapLike[{input}]"))?;
    let list = values.elements().ok_or_else(|| format!("Not a json array: {values}"))?;
    let entries = list.iter().map(entry).collect::<Result<Vec<_>, _>>()?;
    let replace = match json::get(fields, "replace") {
        Some(JsonElement::Bool(replace)) => *replace,
        Some(other) => return Err(format!("Not a boolean: {other}")),
        None => false,
    };
    Ok((entries, replace))
}

fn entry(value: &JsonElement) -> Result<Entry, String> {
    match value {
        JsonElement::String(text) => tag_or_element(text, true),
        JsonElement::Object(fields) => {
            let id = json::get(fields, "id")
                .ok_or_else(|| format!("No key id in MapLike[{value}]"))?
                .as_str()
                .ok_or_else(|| format!("Not a string: {value}"))?;
            let required = match json::get(fields, "required") {
                Some(JsonElement::Bool(required)) => *required,
                Some(other) => return Err(format!("Not a boolean: {other}")),
                None => true,
            };
            tag_or_element(id, required)
        }
        other => Err(format!("Not a string: {other}")),
    }
}

fn tag_or_element(text: &str, required: bool) -> Result<Entry, String> {
    let (tag, raw) = match text.strip_prefix('#') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let id = identifier::read(raw)?;
    Ok(Entry { id, tag, required })
}

pub fn build_tags<T: Clone + PartialEq>(
    builders: &TagBuilders,
    element: impl Fn(&str, bool) -> Option<T>,
    thread: &str,
) -> HashMap<String, Vec<T>> {
    build_tags_reporting(builders, element, |message| log::error_from(thread, &message))
}

pub fn build_tags_reporting<T: Clone + PartialEq>(
    builders: &TagBuilders,
    element: impl Fn(&str, bool) -> Option<T>,
    mut report: impl FnMut(String),
) -> HashMap<String, Vec<T>> {
    let mut built: HashMap<String, Vec<T>> = HashMap::new();
    for index in dependency_order(builders) {
        let (id, entries) = &builders[index];
        let mut values: Vec<T> = Vec::new();
        let mut missing: Vec<&Sourced> = Vec::new();
        for sourced in entries {
            let Entry { id: target, tag, required } = &sourced.entry;
            let found: Option<Vec<T>> = if *tag {
                built.get(target).cloned()
            } else {
                element(target, *required).map(|value| vec![value])
            };
            match found {
                Some(found) => {
                    for value in found {
                        if !values.contains(&value) {
                            values.push(value);
                        }
                    }
                }
                None if *required => missing.push(sourced),
                None => {}
            }
        }
        if missing.is_empty() {
            built.insert(id.clone(), values);
        } else {
            let references: Vec<String> = missing.iter().map(ToString::to_string).collect();
            report(format!("Couldn't load tag {id} as it is missing following references: {}", references.join(", ")));
        }
    }
    built
}

fn dependency_order(builders: &TagBuilders) -> Vec<usize> {
    let hashes: Vec<i32> = builders.iter().map(|(id, _)| identifier_hash(id)).collect();
    let keys = hash_map_order(&hashes);
    let index_of = |id: &str| builders.iter().position(|(known, _)| known == id);
    let mut direct: HashMap<usize, Vec<String>> = HashMap::new();
    for required in [true, false] {
        for &key in &keys {
            for sourced in &builders[key].1 {
                let entry = &sourced.entry;
                if entry.tag && entry.required == required && !is_cyclic(builders, &direct, &builders[key].0, &entry.id) {
                    let dependencies = direct.entry(key).or_default();
                    if !dependencies.contains(&entry.id) {
                        dependencies.push(entry.id.clone());
                    }
                }
            }
        }
    }
    let mut visited: HashSet<String> = HashSet::new();
    let mut order = Vec::new();
    for &key in &keys {
        visit(builders, &direct, &builders[key].0, &mut visited, &mut order, &index_of);
    }
    order
}

fn dependencies_of<'a>(builders: &TagBuilders, direct: &'a HashMap<usize, Vec<String>>, id: &str) -> Vec<&'a str> {
    let Some(index) = builders.iter().position(|(known, _)| known == id) else {
        return Vec::new();
    };
    let Some(list) = direct.get(&index) else {
        return Vec::new();
    };
    let hashes: Vec<i32> = list.iter().map(|id| identifier_hash(id)).collect();
    hash_map_order_in(&hashes, grown_capacity(DEPENDENCY_SET_CAPACITY, list.len()))
        .into_iter()
        .map(|at| list[at].as_str())
        .collect()
}

fn is_cyclic(builders: &TagBuilders, direct: &HashMap<usize, Vec<String>>, from: &str, to: &str) -> bool {
    let dependencies = dependencies_of(builders, direct, to);
    dependencies.contains(&from) || dependencies.iter().any(|dependency| is_cyclic(builders, direct, from, dependency))
}

fn visit(
    builders: &TagBuilders,
    direct: &HashMap<usize, Vec<String>>,
    id: &str,
    visited: &mut HashSet<String>,
    order: &mut Vec<usize>,
    index_of: &impl Fn(&str) -> Option<usize>,
) {
    if !visited.insert(id.to_owned()) {
        return;
    }
    for dependency in dependencies_of(builders, direct, id) {
        visit(builders, direct, dependency, visited, order, index_of);
    }
    if let Some(index) = index_of(id) {
        order.push(index);
    }
}
