//! Modded blocks, and the hooks that run inside the game's own logic.
//!
//! A modpack build of the server (see `CALCITE_MODPACK` in `crates/vanilla`) already knows a mod's blocks: their states,
//! shapes, sounds and the vanilla behaviour of the class they extend. What a mod changes with Mixins in vanilla code
//! comes here. These hooks run in the middle of the game's tick, where the server is busy, so unlike events they get no
//! [`Ctx`](crate::Ctx) and do not borrow the mod: they are `Fn + Send + Sync`, and state they share with the mod's
//! commands goes behind an `Arc`.

use std::fmt;
use std::sync::Arc;

use crate::types::{BlockPos, LevelId};

/// What a minecart speed hook sees, from inside the minecart's tick.
pub struct MinecartSpeed<'a> {
    /// The cart's UUID.
    pub cart: u128,
    pub level: &'a LevelId,
    pub position: [f64; 3],
    /// The cart's motion, blocks per tick.
    pub motion: [f64; 3],
    pub game_time: i64,
    /// The top speed the game would use, blocks per tick.
    pub base: f64,
    blocks: &'a dyn Fn(BlockPos) -> String,
}

impl<'a> MinecartSpeed<'a> {
    /// For the server and for tests: `blocks` answers the block state at a position, as `name[property=value,...]`.
    pub fn new(cart: u128, level: &'a LevelId, (position, motion): ([f64; 3], [f64; 3]), game_time: i64, base: f64, blocks: &'a dyn Fn(BlockPos) -> String) -> MinecartSpeed<'a> {
        MinecartSpeed { cart, level, position, motion, game_time, base, blocks }
    }

    /// The block state at `pos`, such as `minecraft:rail[shape=north_south,waterlogged=false]`. Air where the chunk is
    /// not loaded.
    pub fn block(&self, pos: BlockPos) -> String {
        (self.blocks)(pos)
    }

    /// The block the cart is in: `cart.blockPosition()`.
    pub fn block_position(&self) -> BlockPos {
        BlockPos::new(self.position[0].floor() as i32, self.position[1].floor() as i32, self.position[2].floor() as i32)
    }
}

impl fmt::Debug for MinecartSpeed<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MinecartSpeed")
            .field("cart", &self.cart)
            .field("level", &self.level)
            .field("position", &self.position)
            .field("motion", &self.motion)
            .field("game_time", &self.game_time)
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

/// Answers a minecart's top speed, blocks per tick, given what the game would use.
pub type MinecartSpeedHook = Arc<dyn Fn(&MinecartSpeed<'_>) -> f64 + Send + Sync>;

/// Answers the push a powered rail gives, given the rail's state and the game's push.
pub type RailPushHook = Arc<dyn Fn(&str, f64) -> f64 + Send + Sync>;

/// What a mod registered about modded content.
#[derive(Default, Clone)]
pub struct Content {
    /// `(block, vanilla block)`: game code that asks whether a block is the vanilla one also says yes for the modded
    /// one.
    pub behaves_like: Vec<(String, String)>,
    pub minecart_speed: Vec<MinecartSpeedHook>,
    pub rail_push: Vec<RailPushHook>,
}

impl fmt::Debug for Content {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Content")
            .field("behaves_like", &self.behaves_like)
            .field("minecart_speed", &self.minecart_speed.len())
            .field("rail_push", &self.rail_push.len())
            .finish()
    }
}

/// Splits a block state as [`MinecartSpeed::block`] gives it into its name and the value of one property.
pub fn block_property<'s>(state: &'s str, property: &str) -> Option<&'s str> {
    let (_, rest) = state.split_once('[')?;
    rest.trim_end_matches(']').split(',').find_map(|pair| pair.split_once('=').filter(|(key, _)| *key == property).map(|(_, value)| value))
}

/// The block's name without its properties.
pub fn block_name(state: &str) -> &str {
    state.split_once('[').map_or(state, |(name, _)| name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_block_states() {
        let state = "copper_rails:copper_powered_rail[powered=true,shape=north_south,waterlogged=false]";
        assert_eq!(block_name(state), "copper_rails:copper_powered_rail");
        assert_eq!(block_property(state, "powered"), Some("true"));
        assert_eq!(block_property(state, "shape"), Some("north_south"));
        assert_eq!(block_property(state, "facing"), None);
        assert_eq!(block_name("minecraft:air"), "minecraft:air");
        assert_eq!(block_property("minecraft:air", "shape"), None);
    }

    #[test]
    fn finds_the_cart_block() {
        let level = LevelId::new("minecraft:overworld");
        let blocks = |_: BlockPos| "minecraft:air".to_owned();
        let speed = MinecartSpeed::new(1, &level, ([0.5, -59.9375, -0.5], [0.0; 3]), 0, 0.4, &blocks);
        assert_eq!(speed.block_position(), BlockPos::new(0, -60, -1));
    }
}
