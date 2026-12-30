use std::rc::Rc;

use calcite_java::mth::floor;

use super::super::arguments::{anchor, axes, dimension, entity, heightmap, position};
use super::super::message::{CommandError, failure};
use super::super::source::{Anchor, CommandSource, Sources};
use super::super::{Ctx, Modifier};
use crate::game::Game;
use super::super::target::View;
use super::relations::RELATIONS;
use crate::game::play::look_rotation;
use crate::world::ChunkState;

const TARGETS: &str = "targets";
const POS: &str = "pos";
const ROT: &str = "rot";
const ANCHOR: &str = "anchor";
const AXES: &str = "axes";
const DIMENSION: &str = "dimension";
const HEIGHTMAP: &str = "heightmap";
const NOT_LOADED: &str = "argument.pos.unloaded";
const WORLD_LIMIT: i32 = 30_000_000;

pub fn modifiers() -> Vec<(String, Modifier)> {
    let mut list: Vec<(String, Modifier)> = vec![
        ("execute as targets".to_owned(), as_entities),
        ("execute at targets".to_owned(), at_entities),
        ("execute positioned pos".to_owned(), positioned),
        ("execute positioned as targets".to_owned(), positioned_as),
        ("execute positioned over heightmap".to_owned(), positioned_over),
        ("execute rotated rot".to_owned(), rotated),
        ("execute rotated as targets".to_owned(), rotated_as),
        ("execute facing entity targets anchor".to_owned(), facing_entities),
        ("execute facing pos".to_owned(), facing_position),
        ("execute align axes".to_owned(), align),
        ("execute anchored anchor".to_owned(), anchored),
        ("execute in dimension".to_owned(), in_dimension),
    ];
    for (relation, modifier) in RELATIONS {
        list.push((format!("execute on {relation}"), modifier));
    }
    list
}

fn each_target(
    game: &Game,
    context: &Ctx,
    change: impl Fn(&CommandSource, View) -> CommandSource,
) -> Result<Sources, CommandError> {
    let source = &context.source;
    let targets = game.find_entities(entity(context, TARGETS), source)?;
    Ok(targets
        .into_iter()
        .filter_map(|target| game.view(target))
        .map(|view| Rc::new(change(source, view)))
        .collect())
}

fn single(source: CommandSource) -> Result<Sources, CommandError> {
    Ok(smallvec::smallvec![Rc::new(source)])
}

fn as_entities(game: &mut Game, context: &Ctx) -> Result<Sources, CommandError> {
    let source = &context.source;
    let targets = game.find_entities(entity(context, TARGETS), source)?;
    Ok(targets
        .into_iter()
        .filter_map(|target| game.view(target).map(|view| source.with_entity(target, view, &game.shared)))
        .collect())
}

fn at_entities(game: &mut Game, context: &Ctx) -> Result<Sources, CommandError> {
    each_target(game, context, |source, view| {
        CommandSource {
            level: view.level(),
            position: view.position(),
            rotation: view.rotation(),
            ..source.clone()
        }
    })
}

fn positioned(_: &mut Game, context: &Ctx) -> Result<Sources, CommandError> {
    let source = &context.source;
    single(CommandSource {
        position: position(context, POS).position(source),
        anchor: Anchor::Feet,
        ..(**source).clone()
    })
}

fn positioned_as(game: &mut Game, context: &Ctx) -> Result<Sources, CommandError> {
    each_target(game, context, |source, view| source.with_position(view.position()))
}

fn positioned_over(game: &mut Game, context: &Ctx) -> Result<Sources, CommandError> {
    let source = &context.source;
    let [x, _, z] = source.position;
    let [block_x, block_z] = [floor(x), floor(z)];
    let (chunk_x, chunk_z) = (block_x >> 4, block_z >> 4);
    let expected = game.shared.world.levels[source.level].bring_in((chunk_x, chunk_z));
    let world = &game.shared.world;
    let level = &world.levels[source.level];
    let (true, ChunkState::Loaded(chunk)) = (expected, world.chunk(source.level, chunk_x, chunk_z)) else {
        return Err(failure(NOT_LOADED, Vec::new()));
    };
    let kind = heightmap(context, HEIGHTMAP);
    let height = if (-WORLD_LIMIT..WORLD_LIMIT).contains(&block_x) && (-WORLD_LIMIT..WORLD_LIMIT).contains(&block_z) {
        chunk.height(kind, (block_x & 15) as usize, (block_z & 15) as usize) + 1
    } else {
        level.sea_level + 1
    };
    single(source.with_position([x, f64::from(height), z]))
}

fn rotated(_: &mut Game, context: &Ctx) -> Result<Sources, CommandError> {
    let source = &context.source;
    single(source.with_rotation(position(context, ROT).rotation(source)))
}

fn rotated_as(game: &mut Game, context: &Ctx) -> Result<Sources, CommandError> {
    each_target(game, context, |source, view| source.with_rotation(view.rotation()))
}

fn facing_entities(game: &mut Game, context: &Ctx) -> Result<Sources, CommandError> {
    let anchor = anchor(context, ANCHOR);
    each_target(game, context, |source, view| {
        facing(source, view.anchor_position(&game.shared, anchor == Anchor::Eyes))
    })
}

fn facing_position(_: &mut Game, context: &Ctx) -> Result<Sources, CommandError> {
    let source = &context.source;
    single(facing(source, position(context, POS).position(source)))
}

fn facing(source: &CommandSource, target: [f64; 3]) -> CommandSource {
    source.with_rotation(look_rotation(source.anchored_position(), target))
}



fn align(_: &mut Game, context: &Ctx) -> Result<Sources, CommandError> {
    let source = &context.source;
    let axes = axes(context, AXES);
    let position = std::array::from_fn(|axis| {
        let value = source.position[axis];
        if axes[axis] { f64::from(floor(value)) } else { value }
    });
    single(source.with_position(position))
}

fn anchored(_: &mut Game, context: &Ctx) -> Result<Sources, CommandError> {
    single(CommandSource {
        anchor: anchor(context, ANCHOR),
        ..(*context.source).clone()
    })
}

fn in_dimension(game: &mut Game, context: &Ctx) -> Result<Sources, CommandError> {
    let source = &context.source;
    let world = &game.shared.world;
    let level = dimension(world, context, DIMENSION)?;
    if level == source.level {
        return single((**source).clone());
    }
    let from = world.levels[source.level].dimension_type;
    let scale = from.teleportation_scale(world.levels[level].dimension_type);
    let [x, y, z] = source.position;
    single(CommandSource {
        level,
        position: [x * scale, y, z * scale],
        ..(**source).clone()
    })
}
