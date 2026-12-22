use calcite_data::{entry_id, registry};

pub fn exists(name: &str) -> bool {
    registry(name).is_some() || calcite_data::synchronized_registries().iter().any(|synced| synced.name == name)
}

pub fn id_of(name: &str, entry: &str) -> Option<u32> {
    entry_id(name, entry)
}

pub fn contains(name: &str, id: u32) -> bool {
    match registry(name) {
        Some(built_in) => built_in.name_of(id as usize).is_some(),
        None => calcite_data::synchronized_registries()
            .iter()
            .find(|synced| synced.name == name)
            .is_some_and(|synced| (id as usize) < synced.entries.len()),
    }
}

pub fn name_of(name: &str, id: u32) -> &'static str {
    let found = match registry(name) {
        Some(built_in) => built_in.name_of(id as usize),
        None => calcite_data::synchronized_registries()
            .iter()
            .find(|synced| synced.name == name)
            .and_then(|synced| synced.entries.get(id as usize).copied()),
    };
    found.unwrap_or_else(|| panic!("{name} has no entry {id}"))
}

pub fn tag_exists(name: &str, tag: &str) -> bool {
    calcite_data::tags().get(name, tag).is_some() || calcite_data::mod_pack_defines_tag(name, tag)
}

pub fn tag_entries(name: &str, tag: &str) -> Option<Vec<u32>> {
    calcite_data::tags().get(name, tag).map(<[u32]>::to_vec)
}
