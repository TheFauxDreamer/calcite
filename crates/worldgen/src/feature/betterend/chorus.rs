//! What Better End changes about vanilla's chorus plants (`ChorusPlantBlockMixin`, `ChorusFlowerBlockMixin`).

use std::sync::LazyLock;

use calcite_data::{Block, BlockState};

use crate::feature::blocks::{block, tag};
use crate::tags::BlockTag;

struct Ground {
    nylium: Block,
    end_stone: Block,
    end_stones: &'static BlockTag,
}

static GROUND: LazyLock<Option<Ground>> = LazyLock::new(|| {
    Block::from_name("betterend:chorus_nylium").map(|nylium| Ground { nylium, end_stone: block("minecraft:end_stone"), end_stones: tag("wunder:surfaces/end/stones") })
});

/// Whether chorus plants grow the mod's way here at all.
pub fn changes_chorus() -> bool {
    GROUND.is_some()
}

/// Whether a chorus plant above this always reaches down to it.
pub fn on_end_stones(state: BlockState) -> bool {
    GROUND.as_ref().is_some_and(|ground| ground.end_stones.contains(state.block()))
}

pub fn is_chorus_nylium(state: BlockState) -> bool {
    GROUND.as_ref().is_some_and(|ground| ground.nylium == state.block())
}

pub(in crate::feature) fn holds_chorus(state: BlockState) -> bool {
    GROUND.as_ref().is_some_and(|ground| ground.nylium == state.block() || ground.end_stone == state.block())
}
