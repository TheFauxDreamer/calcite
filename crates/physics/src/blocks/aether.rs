//! The shapes of The Aether's blocks that change with who touches them: aerclouds (`AercloudBlock`,
//! `BlueAercloudBlock`), boss doorways (`DoorwayBlock`) and berry bushes (`BerryBushBlock`). A build without the mod
//! has no block with these rules.

use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};

use calcite_data::{BlockState, entity_type_id};

use super::is_aercloud;
use crate::context::CollisionContext;
use crate::getter::BlockGetter;
use crate::shape::{VoxelShape, box_shape};

pub(super) const INVISIBLE: u8 = 1;
/// The height an entity sinks to in a cloud it falls into fast enough.
const FALLING_HEIGHT: f64 = 0.9;
const FALLING_DISTANCE: f64 = 2.5;
const INVISIBLE_OUTLINE: [[f64; 3]; 2] = [[5.0 / 16.0; 3], [11.0 / 16.0; 3]];

static BERRY_BUSH_PASSABLE: AtomicBool = AtomicBool::new(false);

struct Bosses {
    slider: Option<usize>,
    valkyrie_queen: Option<usize>,
    sun_spirit: Option<usize>,
}

static BOSSES: LazyLock<Bosses> = LazyLock::new(|| Bosses {
    slider: entity_type_id("aether:slider"),
    valkyrie_queen: entity_type_id("aether:valkyrie_queen"),
    sun_spirit: entity_type_id("aether:sun_spirit"),
});

/// Whether berry bushes let entities through, as sweet berry bushes do: the server config's `berry_bush_consistency`.
pub fn set_berry_bush_passable(passable: bool) {
    BERRY_BUSH_PASSABLE.store(passable, Ordering::Relaxed);
}

fn has_cloud_above(getter: &impl BlockGetter, [x, y, z]: [i32; 3]) -> bool {
    is_aercloud(getter.block_state([x, y + 1, z]))
}

pub(super) fn aercloud(standing: VoxelShape, getter: &impl BlockGetter, pos: [i32; 3], context: &CollisionContext) -> VoxelShape {
    if has_cloud_above(getter, pos) {
        return VoxelShape::block();
    }
    falling(context).unwrap_or(standing)
}

pub(super) fn blue_aercloud(standing: VoxelShape, getter: &impl BlockGetter, pos: [i32; 3], context: &CollisionContext) -> VoxelShape {
    if matches!(context, CollisionContext::Empty { .. }) {
        return aercloud(standing, getter, pos, context);
    }
    falling(context).unwrap_or_else(VoxelShape::empty)
}

fn falling(context: &CollisionContext) -> Option<VoxelShape> {
    let entity = context.entity()?;
    (entity.fall_distance > FALLING_DISTANCE && !entity.gliding).then(|| box_shape([0.0; 3], [1.0, FALLING_HEIGHT, 1.0]))
}

/// The boss a doorway holds in, by the dungeon its stone belongs to.
fn held_boss(state: BlockState) -> Option<usize> {
    let name = state.block().name();
    if name.ends_with("angelic_stone") {
        BOSSES.valkyrie_queen
    } else if name.ends_with("hellfire_stone") {
        BOSSES.sun_spirit
    } else {
        BOSSES.slider
    }
}

pub(super) fn doorway(state: BlockState, standing: VoxelShape, context: &CollisionContext) -> VoxelShape {
    let kind = context.entity().and_then(|entity| entity.kind);
    if kind.is_some() && kind == held_boss(state) { VoxelShape::block() } else { standing }
}

/// Only a creative player can point at an invisible doorway.
pub(super) fn invisible_doorway_outline(context: &CollisionContext) -> VoxelShape {
    if context.entity().is_some_and(|entity| entity.creative) {
        let [min, max] = INVISIBLE_OUTLINE;
        box_shape(min, max)
    } else {
        VoxelShape::empty()
    }
}

pub(super) fn berry_bush(standing: VoxelShape) -> VoxelShape {
    if BERRY_BUSH_PASSABLE.load(Ordering::Relaxed) { VoxelShape::empty() } else { standing }
}
