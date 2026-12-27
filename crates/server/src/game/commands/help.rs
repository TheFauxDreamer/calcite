use std::rc::Rc;

use calcite_brigadier::usage::smart_usage;
use calcite_brigadier::{ROOT, StringReader};
use calcite_nbt::Tag;

use super::super::Game;
use super::message::{CommandError, failure};
use super::{COMMANDS, Ctx, Executor, Vanilla, arguments};

pub const EXECUTORS: &[(&str, Executor)] = &[("help", help), ("help command", help_command)];

/// Whether the source may use a command. A mod's command can have a permission of its own.
#[cfg(feature = "mods")]
fn permitted(game: &Game, context: &Ctx, node: usize) -> bool {
    super::mod_commands::permitted(game, &context.source, node)
}

#[cfg(not(feature = "mods"))]
fn permitted(_: &Game, _: &Ctx, _: usize) -> bool {
    true
}

/// The usage of each command under a node that the source may use.
fn usage(game: &Game, context: &Ctx, node: usize) -> Vec<(usize, String)> {
    let mut usage = smart_usage::<Vanilla>(&COMMANDS.tree, node, &context.source);
    usage.retain(|(command, _)| permitted(game, context, *command));
    usage
}

fn help(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let usage = usage(game, context, ROOT);
    for (_, line) in &usage {
        game.send_success(&context.source, || Tag::String(format!("/{line}")), false);
    }
    Ok(usage.len() as i32)
}

fn help_command(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let command = arguments::string(context, "command");
    let parse = calcite_brigadier::parse::<Vanilla>(
        &COMMANDS.tree,
        StringReader::new(command),
        Rc::clone(&context.source),
    );
    let Some(last) = parse.context.nodes.last() else {
        return Err(failure("commands.help.failed", Vec::new()));
    };
    if !parse.context.nodes.iter().all(|parsed| permitted(game, context, parsed.node)) {
        return Err(failure("commands.help.failed", Vec::new()));
    }
    let usage = usage(game, context, last.node);
    for (_, line) in &usage {
        game.send_success(
            &context.source,
            || Tag::String(format!("/{} {line}", parse.reader.string())),
            false,
        );
    }
    Ok(usage.len() as i32)
}
