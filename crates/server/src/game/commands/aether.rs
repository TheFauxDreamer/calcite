//! `/aether` (`AetherCommands`): the Aether's time, its eternal day, a player's life shards and the Sun Altar's
//! whitelist.

use std::sync::{Arc, LazyLock};

use calcite_brigadier::Suggestions;
use calcite_mod_api::{ArgType, CommandSpec, Requirement, Suggested, SuggestionProvider};
use calcite_nbt::Tag;

use super::super::Game;
use super::super::text::Text;
use super::arguments::{boolean, integer, profiles};
use super::message::{CommandError, Message, failure};
use super::suggestions::{Builder, Suggester, matching};
use super::{Ctx, Executor};
use crate::messages::ConnectionId;
use crate::modded::aether::config::{config, set_sun_altar_whitelist};
use crate::modded::aether::player::payload;
use crate::modded::aether::present;
use crate::modded::aether::time::{AetherTime, CLOCK, day_length_multiplier};
use crate::players::sun_altar;

const DAY: i32 = 1000;
const NOON: i32 = 6000;
const NIGHT: i32 = 13000;
const MIDNIGHT: i32 = 18000;
const TICKS_PER_DAY: i64 = 24000;
const GAMEMASTERS: u8 = 2;
const OWNERS: u8 = 4;
const MAX_SHARDS: i32 = 10;
const TOLD_WITHIN: f64 = 5.0;

pub const EXECUTORS: &[(&str, Executor)] = &[
    ("aether time set day", |game, context| set_named_time(game, context, DAY)),
    ("aether time set noon", |game, context| set_named_time(game, context, NOON)),
    ("aether time set night", |game, context| set_named_time(game, context, NIGHT)),
    ("aether time set midnight", |game, context| set_named_time(game, context, MIDNIGHT)),
    ("aether time set time", |game, context| set_time(game, context, integer(context, "time"))),
    ("aether time add time", add_time),
    ("aether time query daytime", |game, context| {
        let time = scaled_day_time(game, context) as i32;
        query_time(game, context, time)
    }),
    ("aether time query day", |game, context| {
        let day = scaled_day_time(game, context) / (TICKS_PER_DAY * day_length_multiplier()) % i64::from(i32::MAX);
        query_time(game, context, day as i32)
    }),
    ("aether eternal_day set option", set_eternal_day),
    ("aether eternal_day query", query_eternal_day),
    ("aether player life_shards set targets value", set_life_shards),
    ("aether sun_altar_whitelist on", enable),
    ("aether sun_altar_whitelist off", disable),
    ("aether sun_altar_whitelist list", show_list),
    ("aether sun_altar_whitelist add targets", add_players),
    ("aether sun_altar_whitelist remove targets", remove_players),
    ("aether sun_altar_whitelist reload", reload),
];
pub const SUGGESTERS: &[(&str, Suggester)] = &[
    ("aether player life_shards set targets", suggest_online),
    ("aether sun_altar_whitelist add targets", suggest_unlisted),
    ("aether sun_altar_whitelist remove targets", suggest_listed),
];

fn node(name: &str, argument: Option<ArgType>, runs: bool, children: Vec<CommandSpec>) -> CommandSpec {
    // The executors and suggestions are found by path; the spec only says that there are some.
    CommandSpec { name: name.to_owned(), argument, requirement: None, handler: runs.then_some(0), suggests: None, children }
}

fn group(name: &str, children: Vec<CommandSpec>) -> CommandSpec {
    node(name, None, false, children)
}

fn run(name: &str) -> CommandSpec {
    node(name, None, true, Vec::new())
}

fn restricted(level: u8, spec: CommandSpec) -> CommandSpec {
    CommandSpec { requirement: Some(Requirement::Level(level)), ..spec }
}

fn targets(runs: bool, children: Vec<CommandSpec>) -> CommandSpec {
    let suggests = Some(SuggestionProvider(Arc::new(|_| Suggested::default())));
    CommandSpec { suggests, ..node("targets", Some(ArgType::GameProfile), runs, children) }
}

static TREE: LazyLock<CommandSpec> = LazyLock::new(|| {
    let time = || node("time", Some(ArgType::Time { min: 0 }), true, Vec::new());
    group("aether", vec![
        restricted(GAMEMASTERS, group("time", vec![
            group("set", vec![run("day"), run("noon"), run("night"), run("midnight"), time()]),
            group("add", vec![time()]),
            group("query", vec![run("daytime"), run("day")]),
        ])),
        restricted(GAMEMASTERS, group("eternal_day", vec![
            group("set", vec![node("option", Some(ArgType::Bool), true, Vec::new())]),
            run("query"),
        ])),
        restricted(GAMEMASTERS, group("player", vec![group("life_shards", vec![group("set", vec![
            targets(false, vec![node("value", Some(ArgType::Integer { min: Some(0), max: Some(MAX_SHARDS) }), true, Vec::new())]),
        ])])])),
        restricted(OWNERS, group("sun_altar_whitelist", vec![
            run("on"),
            run("off"),
            run("list"),
            group("add", vec![targets(true, Vec::new())]),
            group("remove", vec![targets(true, Vec::new())]),
            run("reload"),
        ])),
    ])
});

pub fn tree() -> Option<&'static CommandSpec> {
    present().then(|| &*TREE)
}

fn tell(game: &Game, context: &Ctx, key: &str, arguments: Vec<Tag>, broadcast: bool) {
    game.send_success(&context.source, || Text::translatable(key, arguments).into_tag(), broadcast);
}

/// `AetherTime.scaledDayTime`, on the old scale where a long day lasts 72000 ticks.
fn scaled_day_time(game: &Game, context: &Ctx) -> i64 {
    let world = &game.shared.world;
    let clock = world.levels[context.source.level].dimension_type.default_clock.and_then(|name| world.clocks.id_of(name));
    clock.map_or(0, |clock| world.clocks.state(clock).total_ticks) * day_length_multiplier()
}

fn set_scaled_day_time(game: &mut Game, time: i64) {
    if let Some(clock) = game.shared.world.clocks.id_of(CLOCK) {
        game.modify_clock(clock, |state| state.total_ticks = (time / day_length_multiplier()).max(0));
    }
}

fn set_named_time(game: &mut Game, context: &Ctx, time: i32) -> Result<i32, CommandError> {
    set_time(game, context, time * day_length_multiplier() as i32)
}

fn set_time(game: &mut Game, context: &Ctx, time: i32) -> Result<i32, CommandError> {
    set_scaled_day_time(game, i64::from(time));
    tell(game, context, "commands.time.set", vec![Tag::Int(time)], true);
    Ok(scaled_day_time(game, context) as i32)
}

fn add_time(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let time = scaled_day_time(game, context) + i64::from(integer(context, "time"));
    set_scaled_day_time(game, time);
    let now = scaled_day_time(game, context) as i32;
    tell(game, context, "commands.time.set", vec![Tag::Int(now)], true);
    Ok(now)
}

fn query_time(game: &mut Game, context: &Ctx, time: i32) -> Result<i32, CommandError> {
    tell(game, context, "commands.time.query", vec![Tag::Int(time)], false);
    Ok(time)
}

fn has_time(game: &Game, context: &Ctx) -> bool {
    game.shared.world.aether_time.is_some() && game.shared.world.aether_time_level() == Some(context.source.level)
}

fn set_eternal_day(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let value = boolean(context, "option");
    if has_time(game, context) {
        let waits = config().sync_aether_time;
        if let Some(time) = &mut game.shared.world.aether_time {
            time.eternal_day = value;
            time.should_wait |= waits;
        }
        let level = context.source.level;
        game.broadcast_in_level(level, &AetherTime::sync_packet("setEternalDay", value));
        if waits {
            game.broadcast_in_level(level, &AetherTime::sync_packet("setShouldWait", true));
        }
        tell(game, context, "commands.aether.capability.time.eternal_day.set", vec![Tag::Byte(value.into())], true);
    }
    Ok(1)
}

fn query_eternal_day(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    if has_time(game, context) {
        let eternal = game.shared.world.aether_time.as_ref().is_some_and(|time| time.eternal_day);
        tell(game, context, "commands.aether.capability.time.eternal_day.query", vec![Tag::Byte(eternal.into())], true);
    }
    Ok(1)
}

fn set_life_shards(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let value = integer(context, "value");
    for target in game.resolve_profiles(profiles(context, "targets"), &context.source)? {
        let Some(id) = game.in_game().find(|(_, player)| player.profile.id == target.id).map(|(id, _)| id) else {
            continue;
        };
        let mut others = Vec::new();
        game.with_arena(id, &mut others, |player, arena| player.reset_life_shards(value, arena));
        game.flush_signals(id);
        let Some(player) = game.player(id) else {
            continue;
        };
        let mut body = player.entity_id().to_be_bytes().to_vec();
        body.extend_from_slice(&value.to_be_bytes());
        let packet = payload("aether:reset_health", &body);
        let center = player.position();
        let name = player.display_name(&game.scoreboard);
        // PacketDistributor.sendToPlayersNear leaves out the player it is about.
        let near: Vec<ConnectionId> = game
            .in_game()
            .filter(|(other, player)| *other != id && player.level_index() == context.source.level)
            .filter(|(_, player)| {
                let at = player.position();
                (0..3).map(|axis| (center[axis] - at[axis]).powi(2)).sum::<f64>() < TOLD_WITHIN * TOLD_WITHIN
            })
            .map(|(id, _)| id)
            .collect();
        for other in near {
            game.send_aether(other, packet.clone());
        }
        tell(game, context, "commands.aether.capability.player.life_shards.set", vec![name, Tag::Int(value)], true);
    }
    Ok(1)
}

fn suggest_online(game: &Game, _: &Ctx, builder: Builder) -> Suggestions<Message> {
    matching(game.in_game().map(|(_, player)| player.profile.name.as_str()), builder)
}

/// The mod asks the server's own whitelist here, not the Sun Altar's.
fn suggest_unlisted(game: &Game, _: &Ctx, builder: Builder) -> Suggestions<Message> {
    let players = &game.shared.players;
    matching(game.in_game().filter(|(_, player)| !players.is_whitelisted(player.profile.id)).map(|(_, player)| player.profile.name.as_str()), builder)
}

fn suggest_listed(game: &Game, _: &Ctx, builder: Builder) -> Suggestions<Message> {
    let names = game.shared.players.whitelist_names();
    matching(names.iter().map(String::as_str), builder)
}

fn enable(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    if config().sun_altar_whitelist {
        return Err(failure("commands.aether.sun_altar_whitelist.alreadyOn", Vec::new()));
    }
    set_sun_altar_whitelist(true);
    tell(game, context, "commands.aether.sun_altar_whitelist.enabled", Vec::new(), true);
    Ok(1)
}

fn disable(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    if !config().sun_altar_whitelist {
        return Err(failure("commands.aether.sun_altar_whitelist.alreadyOff", Vec::new()));
    }
    set_sun_altar_whitelist(false);
    tell(game, context, "commands.aether.sun_altar_whitelist.disabled", Vec::new(), true);
    Ok(1)
}

fn show_list(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let names = sun_altar::names();
    let count = i32::try_from(names.len()).unwrap_or(i32::MAX);
    if names.is_empty() {
        tell(game, context, "commands.aether.sun_altar_whitelist.none", Vec::new(), false);
    } else {
        tell(game, context, "commands.aether.sun_altar_whitelist.list", vec![Tag::Int(count), Tag::String(names.join(", "))], false);
    }
    Ok(count)
}

fn add_players(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let mut count = 0;
    for target in game.resolve_profiles(profiles(context, "targets"), &context.source)? {
        if sun_altar::add(&target) {
            tell(game, context, "commands.aether.sun_altar_whitelist.add.success", vec![Tag::String(target.name)], true);
            count += 1;
        }
    }
    if count == 0 {
        return Err(failure("commands.aether.sun_altar_whitelist.add.failed", Vec::new()));
    }
    Ok(count)
}

fn remove_players(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let mut count = 0;
    for target in game.resolve_profiles(profiles(context, "targets"), &context.source)? {
        if sun_altar::remove(&target) {
            tell(game, context, "commands.aether.sun_altar_whitelist.remove.success", vec![Tag::String(target.name)], true);
            count += 1;
        }
    }
    if count == 0 {
        return Err(failure("commands.aether.sun_altar_whitelist.remove.failed", Vec::new()));
    }
    game.kick_unlisted_players();
    Ok(count)
}

fn reload(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    sun_altar::reload();
    tell(game, context, "commands.aether.sun_altar_whitelist.reloaded", Vec::new(), true);
    Ok(1)
}
