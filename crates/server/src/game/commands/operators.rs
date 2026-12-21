use calcite_brigadier::Suggestions;
use calcite_nbt::Tag;

use super::super::Game;
use super::super::text::Text;
use super::arguments::profiles;
use super::message::{CommandError, Message, failure};
use super::suggestions::{Builder, Suggester, matching};
use super::{Ctx, Executor};

pub const EXECUTORS: &[(&str, Executor)] = &[("op targets", op), ("deop targets", deop)];
pub const SUGGESTERS: &[(&str, Suggester)] = &[("op targets", suggest_non_operators), ("deop targets", suggest_operators)];

fn suggest_non_operators(game: &Game, _: &Ctx, builder: Builder) -> Suggestions<Message> {
    let players = &game.shared.players;
    let names = game
        .in_game()
        .filter(|(_, player)| !players.is_op(player.profile.id))
        .map(|(_, player)| player.profile.name.as_str());
    matching(names, builder)
}

fn suggest_operators(game: &Game, _: &Ctx, builder: Builder) -> Suggestions<Message> {
    matching(game.shared.players.op_names(), builder)
}

fn op(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let targets = game.resolve_profiles(profiles(context, "targets"), &context.source)?;
    let level = game.shared.properties.op_permission_level;
    let mut count = 0;
    for target in targets {
        if game.shared.players.is_op(target.id) {
            continue;
        }
        game.mods_op_changed(target.id);
        game.shared.players.op(&target, level);
        if let Some(id) = game.player_by_uuid(target.id) {
            game.send_player_permission_level(id);
        }
        count += 1;
        game.send_success(
            &context.source,
            || Text::translatable("commands.op.success", vec![Tag::String(target.name.clone())]).into_tag(),
            true,
        );
    }
    if count == 0 {
        return Err(failure("commands.op.failed", Vec::new()));
    }
    Ok(count)
}

fn deop(game: &mut Game, context: &Ctx) -> Result<i32, CommandError> {
    let targets = game.resolve_profiles(profiles(context, "targets"), &context.source)?;
    let mut count = 0;
    for target in targets {
        if !game.shared.players.is_op(target.id) {
            continue;
        }
        game.mods_op_changed(target.id);
        if game.shared.players.deop(target.id)
            && let Some(id) = game.player_by_uuid(target.id)
        {
            game.send_player_permission_level(id);
        }
        count += 1;
        game.send_success(
            &context.source,
            || Text::translatable("commands.deop.success", vec![Tag::String(target.name.clone())]).into_tag(),
            true,
        );
    }
    if count == 0 {
        return Err(failure("commands.deop.failed", Vec::new()));
    }
    game.kick_unlisted_players();
    Ok(count)
}
