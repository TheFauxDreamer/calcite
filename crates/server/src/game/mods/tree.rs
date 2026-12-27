//! The command tree clients get: vanilla's, which is built ahead of time for each permission level, with the mods'
//! commands added under its root.
//!
//! Vanilla numbers the nodes breadth first from the root, so the root is node 0 and comes first. The mods' nodes go after
//! every vanilla node and the root gains them as children, which leaves every vanilla node's bytes and number as they
//! were.

use std::sync::OnceLock;

use calcite_mod_api::{ArgType, CommandSpec, Requirement};
use calcite_protocol::Reader;
use calcite_protocol::{write_utf, write_varint};

use crate::log;

const ARGUMENT_TYPES: &str = "minecraft:command_argument_type";
const TYPE_ROOT: u8 = 0;
const TYPE_LITERAL: u8 = 1;
const TYPE_ARGUMENT: u8 = 2;
const TYPE_MASK: u8 = 3;
const EXECUTABLE: u8 = 4;
const REDIRECT: u8 = 8;
const CUSTOM_SUGGESTIONS: u8 = 16;
const RESTRICTED: u8 = 32;
/// The suggestion type of a node whose completions the server works out, from the registry of suggestion types.
const ASK_SERVER: &str = "minecraft:ask_server";
const SUGGESTION_TYPES: &str = "minecraft:command_suggestion_type";
const MIN: u8 = 1;
const MAX: u8 = 2;
const SINGLE_RESULT: u8 = 1;
const PLAYERS_ONLY: u8 = 2;
const MAX_NAME: usize = 32767;

static WARNED: OnceLock<()> = OnceLock::new();

/// Whether a player may see a node: `permitted(node, default_level)` answers for permission nodes.
pub(in crate::game) struct Viewer<'a> {
    pub level: u8,
    pub permitted: &'a dyn Fn(&str, u8) -> bool,
}

impl Viewer<'_> {
    fn sees(&self, requirement: Option<&Requirement>) -> bool {
        match requirement {
            None => true,
            Some(Requirement::Level(level)) => self.level >= *level,
            Some(Requirement::Permission { node, default_level }) => (self.permitted)(node, *default_level),
        }
    }
}

/// Vanilla's tree with the commands in `specs` that the viewer may use. When the vanilla tree is not laid out as
/// expected, or when there is nothing to add, it comes back unchanged.
pub(in crate::game) fn with_mod_commands(vanilla: &[u8], specs: &[&CommandSpec], viewer: &Viewer) -> Vec<u8> {
    let visible: Vec<&CommandSpec> = specs.iter().copied().filter(|spec| viewer.sees(spec.requirement.as_ref())).collect();
    if visible.is_empty() {
        return vanilla.to_vec();
    }
    match splice(vanilla, &visible, viewer) {
        Some(tree) => tree,
        None => {
            if WARNED.set(()).is_ok() {
                log::warn("The vanilla command tree is not laid out as the mods expect, so clients will not see the mods' commands in it");
            }
            vanilla.to_vec()
        }
    }
}

fn splice(vanilla: &[u8], visible: &[&CommandSpec], viewer: &Viewer) -> Option<Vec<u8>> {
    let (&root_index, entries) = vanilla.split_last()?;
    if root_index != 0 {
        return None;
    }
    let mut reader = Reader::new(entries);
    let count = usize::try_from(reader.varint().ok()?).ok()?;
    let root_start = entries.len() - reader.remaining();
    let flags = reader.u8().ok()?;
    if flags & TYPE_MASK != TYPE_ROOT || flags & REDIRECT != 0 {
        return None;
    }
    let child_count = usize::try_from(reader.varint().ok()?).ok()?;
    let mut children = Vec::with_capacity(child_count + visible.len());
    for _ in 0..child_count {
        children.push(reader.varint().ok()?);
    }
    let after_root = entries.len() - reader.remaining();
    let mut nodes: Vec<Vec<u8>> = Vec::new();
    let mut next = i32::try_from(count).ok()?;
    let mut queue: std::collections::VecDeque<(&CommandSpec, i32)> = std::collections::VecDeque::new();
    for spec in visible {
        children.push(next);
        queue.push_back((spec, next));
        next += 1;
    }
    while let Some((spec, _)) = queue.pop_front() {
        let shown: Vec<&CommandSpec> = spec.children.iter().filter(|child| viewer.sees(child.requirement.as_ref())).collect();
        let mut ids = Vec::with_capacity(shown.len());
        for child in shown {
            ids.push(next);
            queue.push_back((child, next));
            next += 1;
        }
        nodes.push(encode(spec, &ids)?);
    }
    let mut out = Vec::with_capacity(vanilla.len() + nodes.iter().map(Vec::len).sum::<usize>() + 8);
    write_varint(&mut out, next);
    out.push(flags);
    write_varint(&mut out, i32::try_from(children.len()).ok()?);
    for child in children {
        write_varint(&mut out, child);
    }
    debug_assert!(root_start <= after_root);
    out.extend_from_slice(&entries[after_root..]);
    for node in nodes {
        out.extend_from_slice(&node);
    }
    out.push(root_index);
    Some(out)
}

fn encode(spec: &CommandSpec, children: &[i32]) -> Option<Vec<u8>> {
    let mut flags = if spec.argument.is_some() { TYPE_ARGUMENT } else { TYPE_LITERAL };
    if spec.handler.is_some() {
        flags |= EXECUTABLE;
    }
    if spec.suggests.is_some() {
        flags |= CUSTOM_SUGGESTIONS;
    }
    if restricted(spec.requirement.as_ref()) {
        flags |= RESTRICTED;
    }
    let mut out = vec![flags];
    write_varint(&mut out, i32::try_from(children.len()).ok()?);
    for &child in children {
        write_varint(&mut out, child);
    }
    write_utf(&mut out, &spec.name, MAX_NAME).ok()?;
    if let Some(argument) = &spec.argument {
        write_argument(&mut out, argument)?;
        if spec.suggests.is_some() {
            let id = calcite_data::entry_id(SUGGESTION_TYPES, ASK_SERVER).and_then(|id| i32::try_from(id).ok())?;
            write_varint(&mut out, id);
        }
    }
    Some(out)
}

/// Whether vanilla clients ask before running the node from a click: when everyone may use it by default, they need not.
fn restricted(requirement: Option<&Requirement>) -> bool {
    match requirement {
        None | Some(Requirement::Level(0) | Requirement::Permission { default_level: 0, .. }) => false,
        Some(_) => true,
    }
}

/// The name of the vanilla argument type an argument uses.
pub(in crate::game) fn argument_type(argument: &ArgType) -> &'static str {
    match argument {
        ArgType::Bool => "minecraft:bool",
        ArgType::Integer { .. } => "minecraft:integer",
        ArgType::Double { .. } => "minecraft:double",
        ArgType::Word => "minecraft:word",
        ArgType::QuotedString => "minecraft:quoted_string",
        ArgType::GreedyString => "minecraft:greedy_string",
        ArgType::Player | ArgType::Players => "minecraft:entity",
        ArgType::BlockPos => "minecraft:block_pos",
        ArgType::Vec3 => "minecraft:vec3",
        ArgType::ColumnPos => "minecraft:column_pos",
        ArgType::Message => "minecraft:message",
        ArgType::Dimension => "minecraft:dimension",
        ArgType::Uuid => "minecraft:uuid",
        ArgType::GameProfile => "minecraft:game_profile",
        ArgType::Time { .. } => "minecraft:time",
    }
}

fn argument_type_id(name: &str) -> Option<i32> {
    calcite_data::entry_id(ARGUMENT_TYPES, name).and_then(|id| i32::try_from(id).ok())
}

fn write_argument(out: &mut Vec<u8>, argument: &ArgType) -> Option<()> {
    write_varint(out, argument_type_id(argument_type(argument))?);
    match argument {
        ArgType::Integer { min, max } => {
            out.push(if min.is_some() { MIN } else { 0 } | if max.is_some() { MAX } else { 0 });
            for bound in [min, max].into_iter().flatten() {
                out.extend_from_slice(&bound.to_be_bytes());
            }
        }
        ArgType::Double { min, max } => {
            out.push(if min.is_some() { MIN } else { 0 } | if max.is_some() { MAX } else { 0 });
            for bound in [min, max].into_iter().flatten() {
                out.extend_from_slice(&bound.to_be_bytes());
            }
        }
        ArgType::Time { min } => {
            out.push(MIN);
            out.extend_from_slice(&min.to_be_bytes());
        }
        ArgType::Player => out.push(SINGLE_RESULT | PLAYERS_ONLY),
        ArgType::Players => out.push(PLAYERS_ONLY),
        _ => {}
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn literal(name: &str, handler: Option<usize>, children: Vec<CommandSpec>) -> CommandSpec {
        CommandSpec { name: name.to_owned(), argument: None, requirement: None, handler, suggests: None, children }
    }

    #[test]
    fn every_argument_type_is_registered() {
        let all = [
            ArgType::Bool,
            ArgType::Integer { min: None, max: None },
            ArgType::Double { min: None, max: None },
            ArgType::Word,
            ArgType::QuotedString,
            ArgType::GreedyString,
            ArgType::Player,
            ArgType::BlockPos,
            ArgType::Vec3,
            ArgType::Message,
        ];
        for argument in all {
            assert!(argument_type_id(argument_type(&argument)).is_some(), "{argument:?}");
        }
    }

    #[test]
    fn mod_commands_follow_the_vanilla_nodes() {
        let vanilla = calcite_data::command_tree(0, &[]);
        let home = literal(
            "home",
            Some(0),
            vec![CommandSpec { name: "name".to_owned(), argument: Some(ArgType::Word), requirement: None, handler: Some(1), suggests: None, children: Vec::new() }],
        );
        let secret = CommandSpec { requirement: Some(Requirement::Level(2)), ..literal("secret", Some(2), Vec::new()) };
        let viewer = Viewer { level: 0, permitted: &|_, _| false };
        let tree = with_mod_commands(vanilla, &[&home, &secret], &viewer);
        let mut reader = Reader::new(vanilla);
        let vanilla_count = reader.varint().unwrap();
        let mut reader = Reader::new(&tree);
        assert_eq!(reader.varint().unwrap(), vanilla_count + 2);
        assert_eq!(reader.u8().unwrap() & TYPE_MASK, TYPE_ROOT);
        let children = reader.varint().unwrap();
        let mut last = 0;
        for _ in 0..children {
            last = reader.varint().unwrap();
        }
        assert_eq!(last, vanilla_count);
        let mut appended = vec![TYPE_LITERAL | EXECUTABLE];
        write_varint(&mut appended, 1);
        write_varint(&mut appended, vanilla_count + 1);
        appended.extend_from_slice(b"\x04home");
        appended.extend_from_slice(&[TYPE_ARGUMENT | EXECUTABLE, 0]);
        appended.extend_from_slice(b"\x04name");
        write_varint(&mut appended, argument_type_id("minecraft:word").unwrap());
        appended.push(0);
        assert!(tree.ends_with(&appended));
        let operator = Viewer { level: 2, permitted: &|_, _| false };
        let with_secret = with_mod_commands(vanilla, &[&home, &secret], &operator);
        assert!(with_secret.len() > tree.len());
        assert_eq!(with_mod_commands(vanilla, &[&secret], &viewer), vanilla);
    }
}
