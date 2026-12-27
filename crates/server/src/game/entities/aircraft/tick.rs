//! An aircraft's own part of its tick, from the hurt wobble to the blocks it is in. `Game` does what comes before and
//! after, which needs the players.

use calcite_random::RandomSource;

use super::flight::{apply_boost, update_controller, update_velocity};
use super::{Properties, boost_left, flown_by_server, own, own_mut, physique, set_boost, state};
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::entities::vehicle;
use crate::game::play::body::Place;
use crate::world::World;

const MARK_PERIOD: i32 = 10;
const SPLASH_ODDS: i32 = 20;

/// `getSpeedVector`: the speed over the last ten ticks, whoever flew them.
pub fn speed(entity: &Entity) -> [f64; 3] {
    let [last, before] = own(entity).marks;
    [0, 1, 2].map(|axis| (last[axis] - before[axis]) / f64::from(MARK_PERIOD as f32))
}

fn mark(entity: &mut Entity) {
    if entity.tick_count % MARK_PERIOD != 0 {
        return;
    }
    let position = entity.body.position;
    let marks = &mut own_mut(entity).marks;
    *marks = [position, marks[0]];
    if marks[1] == [0.0; 3] {
        marks[1] = position;
    }
}

pub fn tick(entity: &mut Entity, world: &World, level: usize, effects: &mut Vec<Effect>) {
    let place = &world.levels[level];
    let old_position = entity.body.position;
    own_mut(entity).old_yaw = entity.body.rotation[0];
    if entity.body.delta.iter().any(|axis| axis.is_nan()) {
        entity.body.delta = [0.0; 3];
    }
    mark(entity);
    vehicle::heal(entity);
    let aircraft = own_mut(entity);
    aircraft.fire_cooldown = (aircraft.fire_cooldown - 1).max(0);
    entity.fire_ticks = 0;
    let burning = entity.start_burning(place, effects);
    entity.end_base_tick(place, burning);
    let boost = boost_left(&entity.data);
    if boost > 0 {
        set_boost(&mut entity.data, boost - 1);
    }
    if flown_by_server(entity) {
        let properties = Properties::of(entity);
        update_velocity(entity, &properties, place);
        if boost > 0 {
            apply_boost(entity);
        }
        update_controller(entity, &properties);
        let (size, physique, delta) = (entity.size(), physique(entity), entity.body.delta);
        entity.body.move_by(&Place { world, level, size }, &physique, delta);
    }
    entity.apply_block_effects(world, level, old_position, effects);
}

/// `onAboveBubbleColumn`: only splashes, which the server rolls for too.
pub fn above_bubble_column(entity: &mut Entity) -> Option<bool> {
    state(entity)?;
    entity.random.next_float();
    entity.random.next_float();
    if entity.random.next_int_bounded(SPLASH_ODDS) == 0 {
        entity.random.next_float();
    }
    Some(true)
}
