//! `permissions.toml`: groups of players and the permission nodes they have, for mods that check nodes the way
//! fabric-permissions-api does.
//!
//! ```toml
//! # Every player is in "default".
//! [groups.default]
//! nodes = ["homes.home", "homes.sethome"]
//!
//! [groups.admin]
//! members = ["Notch", "069a79f4-44e9-4726-a5be-fca90e38aaf5"]
//! inherits = ["default"]
//! nodes = ["claims.*", "-claims.bypass"]
//! ```
//!
//! A node ending in `.*` covers every node under it, and `*` covers all of them. A leading `-` denies. The most specific
//! matching node decides; between an allow and a deny that are equally specific, the deny wins. When no node matches,
//! the mod's default operator level decides.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io;
use std::path::Path;

use serde::Deserialize;

pub const FILE: &str = "permissions.toml";
const DEFAULT_GROUP: &str = "default";
const WILDCARD: &str = "*";
const DENY: char = '-';

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    groups: BTreeMap<String, Group>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Group {
    #[serde(default)]
    members: Vec<String>,
    #[serde(default)]
    inherits: Vec<String>,
    #[serde(default)]
    nodes: Vec<String>,
}

#[derive(Debug, Default)]
pub struct Permissions {
    groups: BTreeMap<String, Group>,
}

impl Permissions {
    /// Reads the file, or gives no groups when it does not exist.
    pub fn load(path: &Path) -> Result<Permissions, String> {
        match fs::read_to_string(path) {
            Ok(text) => Permissions::parse(&text),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Permissions::default()),
            Err(error) => Err(format!("cannot read {}: {error}", path.display())),
        }
    }

    pub fn parse(text: &str) -> Result<Permissions, String> {
        let file: File = toml::from_str(text).map_err(|error| error.to_string())?;
        Ok(Permissions { groups: file.groups })
    }

    /// What the groups say about a node for this player: `Some(true)` or `Some(false)`, or `None` when no node of theirs
    /// matches.
    pub fn check(&self, uuid: &str, name: &str, node: &str) -> Option<bool> {
        let mut best: Option<(usize, bool)> = None;
        for group in self.groups_of(uuid, name) {
            for granted in &group.nodes {
                let (allows, pattern) = match granted.strip_prefix(DENY) {
                    Some(pattern) => (false, pattern),
                    None => (true, granted.as_str()),
                };
                let Some(specificity) = specificity(pattern, node) else {
                    continue;
                };
                best = match best {
                    Some((known, _)) if known > specificity => best,
                    Some((known, false)) if known == specificity => best,
                    _ => Some((specificity, allows)),
                };
            }
        }
        best.map(|(_, allows)| allows)
    }

    fn groups_of(&self, uuid: &str, name: &str) -> Vec<&Group> {
        let mut pending: Vec<&str> = self
            .groups
            .iter()
            .filter(|(group, members)| *group == DEFAULT_GROUP || members.members.iter().any(|member| member.eq_ignore_ascii_case(name) || member.eq_ignore_ascii_case(uuid)))
            .map(|(group, _)| group.as_str())
            .collect();
        let mut seen = HashSet::new();
        let mut found = Vec::new();
        while let Some(name) = pending.pop() {
            if !seen.insert(name) {
                continue;
            }
            if let Some(group) = self.groups.get(name) {
                pending.extend(group.inherits.iter().map(String::as_str));
                found.push(group);
            }
        }
        found
    }
}

/// How closely a granted pattern matches a node: longer is more specific. `None` when it does not match.
fn specificity(pattern: &str, node: &str) -> Option<usize> {
    if pattern == WILDCARD {
        return Some(0);
    }
    if let Some(prefix) = pattern.strip_suffix(".*") {
        let under = node.strip_prefix(prefix).is_some_and(|rest| rest.starts_with('.'));
        return (under || node == prefix).then_some(prefix.len() + 1);
    }
    (pattern == node).then_some(usize::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    const UUID: &str = "069a79f4-44e9-4726-a5be-fca90e38aaf5";

    fn sample() -> Permissions {
        Permissions::parse(
            r#"
[groups.default]
nodes = ["homes.home", "homes.sethome"]

[groups.admin]
members = ["Notch", "069A79F4-44E9-4726-A5BE-FCA90E38AAF5"]
inherits = ["default", "admin"]
nodes = ["claims.*", "-claims.bypass", "-homes.sethome"]

[groups.root]
members = ["Jeb"]
nodes = ["*", "-claims.*"]
"#,
        )
        .unwrap()
    }

    #[test]
    fn everyone_is_in_default() {
        let permissions = sample();
        assert_eq!(permissions.check("1", "Alex", "homes.home"), Some(true));
        assert_eq!(permissions.check("1", "Alex", "claims.create"), None);
    }

    #[test]
    fn members_match_by_name_or_uuid_ignoring_case() {
        let permissions = sample();
        assert_eq!(permissions.check(UUID, "someone", "claims.create"), Some(true));
        assert_eq!(permissions.check("2", "notch", "claims.trust.add"), Some(true));
        assert_eq!(permissions.check("2", "notch", "claims"), Some(true));
        assert_eq!(permissions.check("2", "notch", "claimsx"), None);
    }

    #[test]
    fn specific_denials_beat_wildcards_and_inherited_allows() {
        let permissions = sample();
        assert_eq!(permissions.check(UUID, "Notch", "claims.bypass"), Some(false));
        assert_eq!(permissions.check(UUID, "Notch", "homes.sethome"), Some(false));
        assert_eq!(permissions.check(UUID, "Notch", "homes.home"), Some(true));
        assert_eq!(permissions.check("3", "Jeb", "anything.at.all"), Some(true));
        assert_eq!(permissions.check("3", "Jeb", "claims.create"), Some(false));
    }

    #[test]
    fn an_equally_specific_deny_wins() {
        let permissions = Permissions::parse("[groups.default]\nnodes = [\"a.b\", \"-a.b\"]").unwrap();
        assert_eq!(permissions.check("1", "x", "a.b"), Some(false));
        let permissions = Permissions::parse("[groups.default]\nnodes = [\"-a.b\", \"a.b\"]").unwrap();
        assert_eq!(permissions.check("1", "x", "a.b"), Some(false));
    }

    #[test]
    fn unknown_keys_are_errors() {
        assert!(Permissions::parse("[groups.default]\nnode = []").is_err());
        assert_eq!(Permissions::parse("").unwrap().check("1", "x", "a"), None);
    }
}
