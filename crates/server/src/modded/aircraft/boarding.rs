//! `AutoEnterRules`: which entities get aboard an aircraft that touches them.

use std::sync::LazyLock;

use calcite_data::{entity_type_id, tagged};

use super::config::config;

const ENTITY_TYPES: &str = "minecraft:entity_type";

#[derive(Default)]
struct Rules {
    exact: Vec<(usize, bool)>,
    tags: Vec<(String, bool)>,
}

static RULES: LazyLock<Rules> = LazyLock::new(|| {
    let mut rules = Rules::default();
    for (key, allowed) in &config().can_enter.0 {
        if !rules.add(key, *allowed) {
            crate::log::warn(&format!("Ignoring invalid canEnter rule '{key}'. Expected an entity ID or an entity-type tag prefixed with '#'."));
        }
    }
    rules
});

/// A name with its namespace, if it is an id at all.
fn identifier(name: &str) -> Option<String> {
    let (namespace, path) = name.split_once(':').unwrap_or(("minecraft", name));
    let namespace = if namespace.is_empty() { "minecraft" } else { namespace };
    let plain = |character: char| character.is_ascii_lowercase() || character.is_ascii_digit() || "_-.".contains(character);
    (namespace.chars().all(plain) && path.chars().all(|character| plain(character) || character == '/')).then(|| format!("{namespace}:{path}"))
}

impl Rules {
    fn add(&mut self, key: &str, allowed: bool) -> bool {
        let (tag, name) = key.strip_prefix('#').map_or((false, key), |name| (true, name));
        let Some(name) = identifier(name) else {
            return false;
        };
        if tag {
            self.tags.push((name, allowed));
            return true;
        }
        let kind = entity_type_id(&name);
        self.exact.extend(kind.map(|kind| (kind, allowed)));
        kind.is_some()
    }

    fn allow(&self, kind: usize, is: impl Fn(&str) -> bool, default: bool) -> bool {
        if let Some((_, allowed)) = self.exact.iter().find(|(known, _)| *known == kind) {
            return *allowed;
        }
        let mut matched = self.tags.iter().filter(|(tag, _)| is(tag)).map(|(_, allowed)| *allowed).peekable();
        if matched.peek().is_none() { default } else { matched.all(|allowed| allowed) }
    }
}

/// `canAutoEnter`.
pub fn may_board(kind: usize) -> bool {
    RULES.allow(kind, |tag| tagged(ENTITY_TYPES, tag, kind as u32), config().default_can_enter)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_beats_a_tag_and_one_refusing_tag_is_enough() {
        let rules = Rules { exact: vec![(3, true)], tags: vec![("a:yes".into(), true), ("a:no".into(), false)] };
        let both = |_: &str| true;
        assert!(rules.allow(3, both, false));
        assert!(!rules.allow(4, both, true));
        assert!(rules.allow(4, |tag| tag == "a:yes", false));
        assert!(!rules.allow(4, |_| false, false));
    }

    #[test]
    fn names_get_vanillas_namespace_and_bad_ones_are_refused() {
        assert_eq!(identifier("cow").as_deref(), Some("minecraft:cow"));
        assert_eq!(identifier("Mod:cow"), None);
    }
}
