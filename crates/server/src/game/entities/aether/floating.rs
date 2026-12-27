//! `FloatingBlockEntity`: a falling block that floats up, and sets where it hits a ceiling.

use calcite_data::{Block, ShapeRule};
use calcite_items::{ItemStack, Patch};
use calcite_protocol::play;

use super::super::entity::Entity;
use super::super::falling::{on_land, physique, replaceable_by_falling, state, stuck_in_water};
use super::super::sections::block_of;
use super::super::tick::Effect;
use crate::game::play::body::Place;
use crate::game::play::pack_block_position;
use crate::world::World;
use crate::world::blocks::UPDATE_ALL;
use crate::world::drops::LootBreaker;
use crate::world::falling::is_free;
use crate::world::interaction::{solidified_powder, with_bool};
use crate::world::portal_kind::END;
use calcite_worldgen::feature::survive::can_survive;

pub const FLOATING_BLOCK: &str = "aether:floating_block";
const GRAVITY: f64 = 0.04;
const DRAG: f64 = 0.98;
const LANDING_DAMPING: [f64; 3] = [0.7, -0.5, 0.7];
const LOST_AFTER: i32 = 100;
const DROPPED_AFTER: i32 = 600;
const MOVING_PISTON: &str = "minecraft:moving_piston";
const WATERLOGGED: &str = "waterlogged";

pub fn tick(entity: &mut Entity, world: &mut World, level: usize, entity_drops: bool) -> Vec<Effect> {
    let mut effects = Vec::new();
    let carried = state(entity).state;
    if carried.is_air() {
        entity.removed = true;
        return effects;
    }
    let first = state(entity).time == 0;
    state(entity).time += 1;
    if first {
        let pos = block_of(entity.body.position);
        if world.levels[level].block(pos).block() == carried.block() {
            world.levels[level].remove_block(pos);
        }
    }
    let old_position = entity.body.position;
    entity.apply_gravity(-entity.gravity(GRAVITY));
    let (size, physique, delta) = (entity.size(), physique(entity), entity.body.delta);
    entity.body.move_by(&Place { world, level, size }, &physique, delta);
    let crossed = entity.handle_portal(world, level, &mut effects);
    let duplicated = crossed.is_some_and(|to| [level, to].iter().any(|&end| world.levels[end].name == END));
    if !entity.removed || duplicated {
        settle(entity, (world, level), (old_position, carried.block()), entity_drops, &mut effects);
    }
    entity.body.delta = entity.body.delta.map(|value| value * DRAG);
    effects
}

/// `FloatingBlockEntity.dropBlock`: a block's own drops, as if broken by hand by nobody.
fn drop_block(entity: &Entity, (world, level): (&mut World, usize), dropped: calcite_data::BlockState, effects: &mut Vec<Effect>) {
    let pos = block_of(entity.body.position);
    let tool = ItemStack::new(0, 0, Patch::default());
    let drops = crate::uncaught::uncaught(world.levels[level].block_loot(dropped, pos, &tool, LootBreaker::Nobody, None));
    effects.extend(drops.into_iter().map(Effect::Drop));
}

fn settle(entity: &mut Entity, (world, level): (&mut World, usize), (old_position, block): ([f64; 3], Block), entity_drops: bool, effects: &mut Vec<Effect>) {
    let carried = state(entity).state;
    let concrete = carried.block().shape_rule() == ShapeRule::ConcretePowder;
    let stuck = if concrete { stuck_in_water(entity, &world.levels[level], old_position) } else { None };
    let pos = stuck.unwrap_or_else(|| block_of(entity.body.position));
    let [vertical, _] = entity.body.collisions();
    let on_ground = entity.body.on_ground;
    let falling = state(entity);
    let (time, natural) = (falling.time, falling.natural);
    let needs_tool = carried.block().requires_correct_tool();
    let dropping = falling.drop_item && entity_drops;
    if (!vertical || on_ground) && stuck.is_none() {
        let here = &world.levels[level];
        let outside = pos[1] <= here.min_y() || pos[1] > here.max_y() + 1;
        if time > LOST_AFTER && outside || time > DROPPED_AFTER {
            if dropping && (!natural || !needs_tool) {
                drop_block(entity, (world, level), carried, effects);
            }
            effects.push(Effect::Discard);
        }
        return;
    }
    let current = world.levels[level].block(pos);
    entity.body.delta = [0, 1, 2].map(|axis| entity.body.delta[axis] * LANDING_DAMPING[axis]);
    if current.block().name() == MOVING_PISTON {
        return;
    }
    if state(entity).cancel_drop {
        effects.push(Effect::Discard);
        return;
    }
    let above = world.levels[level].block([pos[0], pos[1] + 1, pos[2]]);
    let settled = !is_free(above) || stuck.is_some();
    let survives = settled && can_survive(carried, &world.levels[level], pos);
    let unbreakable = current.block().destroy_time() < 0.0;
    if !(replaceable_by_falling(current) && survives || natural && !unbreakable) {
        effects.push(Effect::Discard);
        if dropping && (!natural || !needs_tool || unbreakable) {
            drop_block(entity, (world, level), carried, effects);
        }
        return;
    }
    let mut placing = carried;
    if placing.block().property(WATERLOGGED).is_some() && current.fluid().is_water_source() {
        placing = with_bool(placing, WATERLOGGED, true);
        state(entity).state = placing;
    }
    if !world.levels[level].set_block(pos, placing, UPDATE_ALL) {
        if dropping && (!natural || !needs_tool) {
            effects.push(Effect::Discard);
            drop_block(entity, (world, level), carried, effects);
        }
        return;
    }
    if natural && !current.is_air() {
        drop_block(entity, (world, level), current, effects);
    }
    let here = &mut world.levels[level];
    let packed = pack_block_position(pos[0], pos[1], pos[2]);
    effects.push(Effect::ToTrackers(play::block_update(packed, i32::from(here.block(pos).id()))));
    effects.push(Effect::Discard);
    if let Some(solid) = solidified_powder(here, placing, current, pos).filter(|_| concrete) {
        here.set_block(pos, solid, UPDATE_ALL);
    }
    effects.extend(on_land(entity, block, pos).into_iter().map(broken_anvil_sound));
    if let Some(data) = &state(entity).block_data
        && placing.block_entity_type().is_some()
    {
        here.merge_falling_data(pos, data);
    }
}

/// The Java plays the breaking sound where vanilla plays the landing one.
fn broken_anvil_sound(effect: Effect) -> Effect {
    match effect {
        Effect::LevelEvent(_, pos, data) => Effect::LevelEvent(super::super::falling::ANVIL_BREAKS, pos, data),
        other => other,
    }
}
