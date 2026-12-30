//! The mods' commands in the server's command tree: nodes added after vanilla's, which one executor routes to the mod
//! that registered them.

use std::collections::HashMap;
use std::sync::OnceLock;

use calcite_brigadier::arguments::StringKind;
use calcite_brigadier::{BuiltIn, Flags, Kind, SyntaxError};
use calcite_mod_api::{ArgType, ArgValue, CommandContext, CommandSpec, PlayerId, Requirement, SuggestionProvider, SuggestionRequest};
use calcite_nbt::Tag;

use super::arguments::{Parser, boolean, double, entity, integer, message, position, string};
use super::coordinates::CoordinateType;
use super::message::{CommandError, Message, failure};
use super::source::{Names, Source};
use super::target::Target;
use super::suggestions::Suggester;
use super::{Commands, Ctx, Executor};
use crate::game::Game;
use crate::game::mods::{tag_text, text_tag};
use crate::log;
use crate::mods as host;

const ROOT: usize = 0;
const UNKNOWN_COMMAND: &str = "command.unknown.command";

#[derive(Debug, Clone)]
struct Route {
    slot: usize,
    handler: Option<usize>,
    permission: Option<(String, u8)>,
}

static ROUTES: OnceLock<HashMap<usize, Route>> = OnceLock::new();
/// The mods' own suggestions, by node.
static SUGGESTIONS: OnceLock<HashMap<usize, SuggestionProvider>> = OnceLock::new();

/// The mods' top-level commands that made it into the tree, for the tree clients get.
static ADDED: OnceLock<Vec<&'static CommandSpec>> = OnceLock::new();

pub(in crate::game) fn added() -> &'static [&'static CommandSpec] {
    ADDED.get().map_or(&[], Vec::as_slice)
}

pub(super) fn add(commands: &mut Commands) {
    let mut routes = HashMap::new();
    let mut suggestions = HashMap::new();
    let mut added = Vec::new();
    if let Some(spec) = super::aether::tree() {
        add_built_in(commands, ROOT, "", spec, (super::aether::EXECUTORS, super::aether::SUGGESTERS));
        added.push(spec);
    }
    if let Some(spec) = super::better_end::tree() {
        add_built_in(commands, ROOT, "", spec, (super::better_end::EXECUTORS, &[]));
        added.push(spec);
    }
    for (slot, spec) in host::commands() {
        if commands.tree.child(ROOT, &spec.name).is_some() || added.iter().any(|known: &&CommandSpec| known.name == spec.name) {
            let owner = host::mod_id(*slot).unwrap_or("?");
            log::warn(&format!("Not adding /{} from the mod {owner}: a command with that name already exists", spec.name));
            continue;
        }
        add_node(commands, ROOT, *slot, spec, (&mut routes, &mut suggestions));
        added.push(spec);
    }
    let _ = ROUTES.set(routes);
    let _ = SUGGESTIONS.set(suggestions);
    let _ = ADDED.set(added);
}

type Handlers = (&'static [(&'static str, Executor)], &'static [(&'static str, Suggester)]);

/// Adds the command of a mod the server has built in, whose handlers are known by their nodes' paths.
fn add_built_in(commands: &mut Commands, parent: usize, above: &str, spec: &CommandSpec, handlers: Handlers) {
    let path = if above.is_empty() { spec.name.clone() } else { format!("{above} {}", spec.name) };
    let level = match &spec.requirement {
        Some(Requirement::Level(level) | Requirement::Permission { default_level: level, .. }) => *level,
        None => 0,
    };
    let flags = Flags { level, executable: spec.handler.is_some(), fork: false, modifier: false };
    let id = commands.tree.add(parent, kind(spec), flags);
    commands.grow(id + 1);
    let executor = handlers.0.iter().find(|(known, _)| *known == path);
    assert_eq!(executor.is_some(), spec.handler.is_some(), "/{path} runs when it has an executor");
    if let Some((_, executor)) = executor {
        commands.set_executor(id, *executor);
    }
    let suggester = handlers.1.iter().find(|(known, _)| *known == path);
    assert_eq!(suggester.is_some(), spec.suggests.is_some(), "/{path} suggests when it has a suggester");
    if let Some((_, suggester)) = suggester {
        commands.set_suggester(id, *suggester);
    }
    for child in &spec.children {
        add_built_in(commands, id, &path, child, handlers);
    }
}

fn kind(spec: &CommandSpec) -> Kind<Parser> {
    match &spec.argument {
        None => Kind::Literal(spec.name.clone()),
        Some(argument) => Kind::Argument { name: spec.name.as_str().into(), parser: parser(argument) },
    }
}

type Maps<'a> = (&'a mut HashMap<usize, Route>, &'a mut HashMap<usize, SuggestionProvider>);

fn add_node(commands: &mut Commands, parent: usize, slot: usize, spec: &CommandSpec, (routes, suggestions): Maps<'_>) {
    let (level, permission) = match &spec.requirement {
        None => (0, None),
        Some(Requirement::Level(level)) => (*level, None),
        Some(Requirement::Permission { node, default_level }) => (0, Some((node.clone(), *default_level))),
    };
    let flags = Flags { level, executable: spec.handler.is_some(), fork: false, modifier: false };
    let id = commands.tree.add(parent, kind(spec), flags);
    commands.grow(id + 1);
    if spec.handler.is_some() {
        commands.set_executor(id, execute);
    }
    routes.insert(id, Route { slot, handler: spec.handler, permission });
    if let Some(provider) = &spec.suggests {
        suggestions.insert(id, provider.clone());
    }
    for child in &spec.children {
        add_node(commands, id, slot, child, (&mut *routes, &mut *suggestions));
    }
}

fn parser(argument: &ArgType) -> Parser {
    match argument {
        ArgType::Bool => Parser::Bool,
        ArgType::Integer { min, max } => Parser::Integer { min: min.unwrap_or(i32::MIN), max: max.unwrap_or(i32::MAX) },
        ArgType::Double { min, max } => Parser::Double { min: min.unwrap_or(-f64::MAX), max: max.unwrap_or(f64::MAX) },
        ArgType::Word => Parser::String(StringKind::Word),
        ArgType::QuotedString => Parser::String(StringKind::Phrase),
        ArgType::GreedyString => Parser::String(StringKind::Greedy),
        ArgType::Player => Parser::Entity { single: true, players_only: true },
        ArgType::Players => Parser::Entity { single: false, players_only: true },
        ArgType::BlockPos => Parser::Coordinates(CoordinateType::BlockPos),
        ArgType::Vec3 => Parser::Coordinates(CoordinateType::Vec3),
        ArgType::ColumnPos => Parser::Coordinates(CoordinateType::ColumnPos),
        ArgType::Message => Parser::Message,
        ArgType::Dimension => Parser::Dimension,
        ArgType::Uuid => Parser::Uuid,
        ArgType::GameProfile => Parser::GameProfile,
        ArgType::Time { min } => Parser::Time { min: *min, max: i32::MAX },
    }
}

/// The error for a command whose source lacks a permission it needs: Brigadier doesn't see such a node, so it stops
/// reading in front of it.
pub(super) fn refused(game: &Game, parse: &super::Parse) -> Option<CommandError> {
    let mut context = Some(&parse.context);
    while let Some(read) = context {
        if let Some(node) = read.nodes.iter().find(|parsed| !permitted(game, &read.source, parsed.node)) {
            let mut reader = parse.reader;
            reader.set_cursor(node.range.start);
            let error = if node.range.start == parse.context.range.start { BuiltIn::UnknownCommand } else { BuiltIn::UnknownArgument };
            return Some(SyntaxError::at(error, &reader));
        }
        context = read.child.as_deref();
    }
    None
}

/// A mod argument's own suggestions, when the node has them.
pub(in crate::game) fn suggest(game: &Game, node: usize, builder: &super::suggestions::Builder) -> Option<calcite_brigadier::Suggestions<Message>> {
    let provider = SUGGESTIONS.get()?.get(&node)?;
    let request = SuggestionRequest {
        input: builder.input().to_owned(),
        start: builder.start(),
        levels: (0..game.shared.world.levels.len()).map(|level| game.mods_level_name(level)).collect(),
        players: game.in_game().map(|(_, player)| player.profile.name.clone()).collect(),
    };
    let suggested = (provider.0)(&request);
    let mut offset = builder.create_offset(suggested.start.clamp(builder.start(), builder.input().len()));
    for text in &suggested.texts {
        offset.suggest(text);
    }
    Some(offset.build())
}

/// Whether a source has the permission a mod's command needs. The tree doesn't know it: a node with one is open to all.
pub(in crate::game) fn permitted(game: &Game, source: &super::Source, node: usize) -> bool {
    let Some((permission, default_level)) = ROUTES.get().and_then(|routes| routes.get(&node)).and_then(|route| route.permission.as_ref()) else {
        return true;
    };
    let player = match source.entity {
        Some(Target::Player(id)) => game.player(id),
        _ => None,
    };
    match player {
        Some(player) => game.mods_permitted(player.uuid(), &player.profile.name, permission, *default_level),
        None => source.permission >= *default_level,
    }
}

fn execute(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let routes = ROUTES.get().ok_or_else(unknown)?;
    let node = context.command.ok_or_else(unknown)?;
    let route = routes.get(&node).ok_or_else(unknown)?;
    let handler = route.handler.ok_or_else(unknown)?;
    let source = &context.source;
    let player = match source.entity {
        Some(Target::Player(id)) => game.player(id).map(|player| (player.uuid(), player.profile.name.clone())),
        _ => None,
    };
    if !context.nodes.iter().all(|parsed| permitted(game, source, parsed.node)) {
        return Err(unknown());
    }
    let mut arguments = Vec::new();
    for parsed in context.nodes.iter() {
        let Kind::Argument { name, parser } = &super::COMMANDS.tree.node(parsed.node).kind else {
            continue;
        };
        arguments.push((name.to_string(), argument(game, context, name, parser)?));
    }
    let api_source = calcite_mod_api::CommandSource {
        player: player.as_ref().map(|(uuid, _)| PlayerId(*uuid)),
        name: match (&player, &source.names) {
            (Some((_, name)), _) => name.clone(),
            (None, Names::Fixed(fixed)) => fixed.0.clone(),
            (None, Names::Entity) => "@".to_owned(),
        },
        level: game.mods_level_name(source.level),
        position: source.position,
        rotation: source.rotation,
        op_level: source.permission,
    };
    let mut call = CommandContext::new(api_source, context.input.to_string(), arguments);
    let outcome = host::with_mod(route.slot, "running a command", |loaded| loaded.execute(&mut game.mods_view(), handler, &mut call));
    for text in call.take_failures() {
        game.send_failure(source, text_tag(&text));
    }
    for (text, to_ops) in call.take_feedback() {
        game.send_success(source, || text_tag(&text), to_ops);
    }
    match outcome {
        Some(Ok(result)) => Ok(result),
        Some(Err(error)) => Err(SyntaxError::new(Message::plain(text_tag(&error.0)))),
        None => Err(failure("command.failed", Vec::new())),
    }
}

fn argument(game: &mut Game, context: &Ctx, name: &str, parser: &Parser) -> Result<ArgValue, CommandError> {
    let source: &Source = &context.source;
    Ok(match parser {
        Parser::Bool => ArgValue::Bool(boolean(context, name)),
        Parser::Integer { .. } | Parser::Time { .. } => ArgValue::Integer(integer(context, name)),
        Parser::Double { .. } => ArgValue::Double(double(context, name)),
        Parser::String(_) => ArgValue::String(string(context, name).to_owned()),
        Parser::GameProfile => {
            let found = game.resolve_profiles(super::arguments::profiles(context, name), source)?;
            ArgValue::Players(found.into_iter().map(|profile| PlayerId(profile.id)).collect())
        }
        Parser::Entity { .. } => {
            let found = game.get_players(entity(context, name), source)?;
            ArgValue::Players(found.into_iter().filter_map(|id| game.player(id)).map(|player| PlayerId(player.uuid())).collect())
        }
        Parser::Coordinates(CoordinateType::BlockPos) => {
            let [x, y, z] = position(context, name).block_pos(source);
            ArgValue::BlockPos(calcite_mod_api::BlockPos::new(x, y, z))
        }
        Parser::Coordinates(CoordinateType::ColumnPos) => {
            let [x, _, z] = position(context, name).block_pos(source);
            ArgValue::BlockPos(calcite_mod_api::BlockPos::new(x, 0, z))
        }
        Parser::Coordinates(_) => ArgValue::Vec3(position(context, name).position(source)),
        Parser::Message => {
            let resolved: Tag = game.resolve_message(message(context, name), source)?;
            ArgValue::Message(tag_text(&resolved))
        }
        // DimensionArgument only reads an identifier: the level is looked up when a command asks for it.
        Parser::Dimension => ArgValue::String(super::arguments::identifier(context, name).to_string()),
        Parser::Uuid => ArgValue::Uuid(super::arguments::uuid(context, name)),
        _ => return Err(unknown()),
    })
}

fn unknown() -> CommandError {
    failure(UNKNOWN_COMMAND, Vec::new())
}
