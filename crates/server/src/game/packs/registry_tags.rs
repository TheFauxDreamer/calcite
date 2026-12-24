use calcite_data::{NamedTag, RegistryTagSet, TagSet, entry_id, registry_names};

use super::resources::Resources;
use super::tags::{apply_tag_aliases, build_tags, load_tags, tags_dir};

pub fn load_registry_tags(resources: &Resources, previous: Option<&TagSet>, thread: &str) -> TagSet {
    let mut registries: Vec<&'static str> = registry_names().collect();
    registries.sort_unstable();
    registries.dedup();
    let loaded = registries
        .into_iter()
        .filter_map(|registry| {
            let builders = load_tags(resources, &tags_dir(registry), thread);
            let mut built = build_tags(&builders, |id, _| entry_id(registry, id), thread);
            apply_tag_aliases(resources, registry, &mut built, thread);
            if built.is_empty() {
                return previous.and_then(|tags| tags.registry(registry)).cloned();
            }
            Some(RegistryTagSet {
                registry,
                tags: built.into_iter().map(|(name, entries)| NamedTag { name, entries }).collect(),
            })
        })
        .collect();
    TagSet::new(loaded)
}
