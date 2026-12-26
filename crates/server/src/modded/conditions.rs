//! Resource conditions on a mod's data files: Fabric's `fabric:load_conditions`, and NeoForge's `neoforge:conditions` as
//! Nitrogen turns them into Fabric's (`NeoConditionConversion`). A file whose conditions don't hold is not loaded.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use calcite_java::json::JsonElement;

const KEYS: [&str; 2] = ["fabric:load_conditions", "neoforge:conditions"];

/// Whether the mod is in the modpack: it added something to a registry, or it runs on the mod API.
fn mod_loaded(id: &str) -> bool {
    static NAMESPACES: LazyLock<BTreeSet<&'static str>> = LazyLock::new(|| {
        let entries = calcite_data::fabric_synced_registries().iter().filter_map(|name| calcite_data::registry(name)).flat_map(|registry| registry.entries.iter());
        entries.filter_map(|entry| entry.split_once(':').map(|(namespace, _)| namespace)).collect()
    });
    #[cfg(feature = "mods")]
    if calcite_mod_api::host::is_mod_listed(id) {
        return true;
    }
    NAMESPACES.contains(id) || matches!(id, "java" | "fabricloader") || id.starts_with("fabric-")
}

/// Whether the conditions a file names hold; a file with none always loads.
pub fn hold(json: &JsonElement) -> bool {
    if !calcite_data::modpack_build() {
        return true;
    }
    let JsonElement::Object(members) = json else {
        return true;
    };
    members.iter().filter(|(key, _)| KEYS.contains(&key.as_str())).all(|(_, conditions)| holds(conditions))
}

fn holds(condition: &JsonElement) -> bool {
    let JsonElement::Object(members) = condition else {
        return match condition {
            JsonElement::Array(list) => list.iter().all(holds),
            _ => true,
        };
    };
    let get = |name: &str| members.iter().find(|(key, _)| key == name).map(|(_, value)| value);
    let list = |name: &str| match get(name) {
        Some(JsonElement::Array(list)) => list.as_slice(),
        _ => &[],
    };
    let text = |value: &JsonElement| match value {
        JsonElement::String(text) => text.clone(),
        _ => String::new(),
    };
    let kind = get("condition").or_else(|| get("type")).map(text).unwrap_or_default();
    match kind.split_once(':').map_or(kind.as_str(), |(_, path)| path) {
        "false" => false,
        "not" => !get("value").is_some_and(holds),
        "and" => list("values").iter().all(holds),
        "or" => list("values").iter().any(holds),
        "mod_loaded" => get("modid").is_some_and(|id| mod_loaded(&text(id))),
        "all_mods_loaded" => list("values").iter().all(|id| mod_loaded(&text(id))),
        "any_mods_loaded" => list("values").iter().any(|id| mod_loaded(&text(id))),
        "item_exists" => get("item").is_some_and(|item| calcite_data::entry_id("minecraft:item", &text(item)).is_some()),
        "tag_empty" => get("tag").is_none_or(|tag| calcite_data::tags().get("minecraft:item", &text(tag)).is_none_or(<[u32]>::is_empty)),
        _ => true,
    }
}
