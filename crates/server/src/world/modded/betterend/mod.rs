//! Better End 26.401.4's blocks with code of their own, and those of BCLib and WunderLib that it is built on. What they
//! survive on and turn into beside their neighbours is in `calcite_worldgen::feature::betterend`, and what they do to an
//! entity inside or on top of them in `game/inside/blocks.rs`.

mod aging;
mod anvils;
mod bonemeal;
mod breaking;
mod chairs;
mod dropping;
mod eternal;
mod events;
mod growing;
mod infusion;
mod pedestal;
mod placed;
mod placing;
mod portal;
mod pot;
mod smelter;
mod sponge;
mod terrain;
mod ticking;
mod tools;
mod using;

use calcite_data::{Block, BlockState};
use calcite_items::{ItemStack, Patch};

use super::super::Level;
use super::super::blocks::{Pos, UPDATE_CLIENTS, UPDATE_KNOWN_SHAPE};
use super::super::drops::{ItemDrop, Motion};

pub use anvils::{anvil_level, is_leveled_anvil, worn_by_fall, worn_by_use};
pub use breaking::will_destroy;
pub use chairs::{chair_seat, is_chair_block};
pub use dropping::{POTTED_DROP, anvil_from_item};
pub use eternal::is_active_frame;
pub use events::EndEvent;
pub use pedestal::{Pedestal, PedestalKind, ritual_ring_complete};
pub use portal::{END_PORTAL, is_eternal_portal, portal_id};
pub use super::super::portal::axis_name;
pub use placed::set_placed_by;
pub use placing::{path_source, state_for_placement};
pub use smelter::{SMELTER_SIZE, Smelter, is_smeltable, is_smelter_fuel, smelter_can_place, smelter_can_take_through_face, smelter_slots_for_face, used_recipe};
pub use tools::shears_like_vanilla;
pub use sponge::is_menger_sponge;
pub use pot::FlowerPot;
pub use using::{use_item_on, use_without_item};

/// `BlocksHelper.setWithoutUpdate`: clients hear of the block, its neighbours don't.
const WITHOUT_UPDATE: u32 = UPDATE_CLIENTS | UPDATE_KNOWN_SHAPE;

fn block(name: &str) -> Block {
    Block::from_name(name).unwrap_or_else(|| panic!("Better End has {name}"))
}

fn state(name: &str) -> BlockState {
    block(name).default_state()
}

fn one(block: Block) -> ItemStack {
    ItemStack::new(block.item(), 1, Patch::default())
}

fn stack(item: &str, count: i32) -> ItemStack {
    ItemStack::new(super::super::blocks::item_named(item), count, Patch::default())
}

fn above([x, y, z]: Pos) -> Pos {
    [x, y + 1, z]
}

fn below([x, y, z]: Pos) -> Pos {
    [x, y - 1, z]
}

fn is(state: BlockState, name: &str) -> bool {
    state.block().name() == name
}

impl Level {
    /// `new ItemEntity(level, x, y, z, stack)`, added at once.
    fn loose_item(&mut self, position: [f64; 3], stack: ItemStack) {
        self.queue_drop(ItemDrop { position, stack, motion: Motion::Loose });
    }

    /// `MHelper.randRange`: both ends count.
    fn between(&mut self, min: i32, max: i32) -> i32 {
        use calcite_random::RandomSource;
        self.random.next_int_bounded(max - min + 1) + min
    }

    /// `isSourceOfType(Fluids.WATER)`.
    fn water_source_at(&self, pos: Pos) -> bool {
        self.block(pos).fluid().is_water_source()
    }
}
