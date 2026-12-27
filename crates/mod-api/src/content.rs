//! Modded blocks, and the hooks that run inside the game's own logic.
//!
//! A modpack build of the server (see `CALCITE_MODPACK` in `crates/vanilla`) already knows a mod's blocks: their states,
//! shapes, sounds and the vanilla behaviour of the class they extend. What a mod changes with Mixins in vanilla code
//! comes here. These hooks run in the middle of the game's tick, where the server is busy, so unlike events they get no
//! [`Ctx`](crate::Ctx) and do not borrow the mod: they are `Fn + Send + Sync`, and state they share with the mod's
//! commands goes behind an `Arc`.

use std::fmt;
use std::sync::Arc;

use crate::types::{BlockPos, Hand, LevelId};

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

/// An experience orb as [`ExperienceOrbRules`] see it.
#[derive(Debug, Clone, PartialEq)]
pub struct Orb {
    /// The experience it gives; clients draw the orb by it.
    pub value: i32,
    /// How many orbs of that value it stands for, as vanilla stacks them.
    pub count: i32,
    pub age: i32,
    /// Data the rules keep on the orb, saved with it under [`ExperienceOrbRules::saved_key`]. `None` saves nothing.
    pub extra: Option<calcite_nbt::Tag>,
}

/// Mixins on `ExperienceOrb`: how orbs merge, load and are picked up, as a mod like Clumps changes them. Each method gets
/// the game's own answer where there is one. The first mod to register rules has them; later ones are ignored.
pub trait ExperienceOrbRules: Send + Sync {
    /// The key `extra` is saved under, at the top of the orb's data, after vanilla's fields (`addAdditionalSaveData`).
    fn saved_key(&self) -> &'static str;

    /// `readAdditionalSaveData`, after vanilla's fields: sets `extra`, or anything else, from the orb's saved data.
    fn load(&self, orb: &mut Orb, saved: &calcite_nbt::Compound);

    /// The instance `canMerge(ExperienceOrb)`: whether `this`, scanning for orbs to take in, takes `other`.
    fn can_merge(&self, this: &Orb, other: &Orb, vanilla: bool) -> bool;

    /// `merge(ExperienceOrb)`: `this` takes in `other`, which then goes. Replaces vanilla's sum of counts.
    fn merge(&self, this: &mut Orb, other: &Orb);

    /// The static `canMerge(orb, id, value)`: whether a new orb of `value` joins `existing` instead of spawning.
    fn can_join(&self, existing: &Orb, value: i32, vanilla: bool) -> bool;

    /// `tryMergeToExisting` found `existing` for a new orb of `value`. Replaces vanilla's one more count and fresh age.
    fn join(&self, existing: &mut Orb, value: i32);

    /// `playerTouch` for a player. `None` keeps the game's pickup. `Some(values)` takes the whole orb at once and leaves
    /// the player no pickup delay: each value in turn repairs with Mending, then what all of them leave is given as
    /// experience, once.
    fn take(&self, orb: &mut Orb) -> Option<Vec<i32>>;
}

/// An item in a player's hand, as a [`PlayerDamage`] hook sees it. An empty hand is `minecraft:air`.
pub struct HeldItem<'a> {
    pub id: &'a str,
    /// Whether the stack has the `minecraft:blocks_attacks` component, as a shield does.
    pub blocks_attacks: bool,
    tagged: &'a dyn Fn(&str) -> bool,
}

impl<'a> HeldItem<'a> {
    /// For the server and for tests: `tagged` answers whether the item is in an item tag.
    pub fn new(id: &'a str, blocks_attacks: bool, tagged: &'a dyn Fn(&str) -> bool) -> HeldItem<'a> {
        HeldItem { id, blocks_attacks, tagged }
    }

    /// Whether the item is in the item tag, such as `c:tools/shield`.
    pub fn is_in(&self, tag: &str) -> bool {
        (self.tagged)(tag)
    }
}

/// What a player damage hook sees, from inside `Player.actuallyHurt`.
pub struct PlayerDamage<'a> {
    /// The player's UUID.
    pub player: u128,
    /// The damage left after armour, Resistance and Protection, before absorption hearts.
    pub amount: f32,
    /// `isBlocking()`: whether the player holds a shield up, past its delay.
    pub blocking: bool,
    pub main_hand: HeldItem<'a>,
    pub off_hand: HeldItem<'a>,
    source_tagged: &'a dyn Fn(&str) -> bool,
}

impl<'a> PlayerDamage<'a> {
    /// For the server and for tests: `source_tagged` answers whether the damage's type is in a damage type tag.
    pub fn new(player: u128, amount: f32, blocking: bool, (main_hand, off_hand): (HeldItem<'a>, HeldItem<'a>), source_tagged: &'a dyn Fn(&str) -> bool) -> PlayerDamage<'a> {
        PlayerDamage { player, amount, blocking, main_hand, off_hand, source_tagged }
    }

    /// `source.is(tag)`, such as `minecraft:bypasses_shield`.
    pub fn source_is(&self, tag: &str) -> bool {
        (self.source_tagged)(tag)
    }
}

/// What a player damage hook answers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DamageAnswer {
    /// The damage the player takes, before absorption hearts.
    pub amount: f32,
    /// Durability to take from the item in a hand, as `hurtAndBreak` does: Unbreaking applies, and the item can break.
    pub wear: Option<(Hand, i32)>,
}

/// Answers the damage a player takes, given what the game would deal.
pub type PlayerDamageHook = Arc<dyn Fn(&PlayerDamage<'_>) -> DamageAnswer + Send + Sync>;

/// What a mod registered about modded content.
#[derive(Default, Clone)]
pub struct Content {
    /// `(block, vanilla block)`: game code that asks whether a block is the vanilla one also says yes for the modded
    /// one.
    pub behaves_like: Vec<(String, String)>,
    pub minecart_speed: Vec<MinecartSpeedHook>,
    pub rail_push: Vec<RailPushHook>,
    pub orb_rules: Option<Arc<dyn ExperienceOrbRules>>,
    pub player_damage: Vec<PlayerDamageHook>,
}

impl fmt::Debug for Content {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Content")
            .field("behaves_like", &self.behaves_like)
            .field("minecart_speed", &self.minecart_speed.len())
            .field("rail_push", &self.rail_push.len())
            .field("orb_rules", &self.orb_rules.is_some())
            .field("player_damage", &self.player_damage.len())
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
