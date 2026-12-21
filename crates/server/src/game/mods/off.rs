//! The mod hooks when the server is built without the `mods` feature: each does nothing, so the game behaves exactly as
//! upstream Calcite does.

use std::borrow::Cow;

use calcite_protocol::play::Serverbound;

use super::Game;
use super::chat::{ChatTypeBinding, PlayerChatMessage};
use super::play::PlayListener;
use crate::messages::ConnectionId;

impl Game {
    #[inline(always)]
    pub(in crate::game) fn mods_started(&mut self) {}

    #[inline(always)]
    pub(in crate::game) fn mods_stopping(&mut self) {}

    #[inline(always)]
    pub(in crate::game) fn mods_save(&mut self) {}

    #[inline(always)]
    pub(in crate::game) fn mods_tick_start(&mut self) {}

    #[inline(always)]
    pub(in crate::game) fn mods_tick_end(&mut self) {}

    #[inline(always)]
    pub(in crate::game) fn mods_joined(&mut self, _: ConnectionId) {}

    #[inline(always)]
    pub(in crate::game) fn mods_left(&mut self, _: &PlayListener) {}

    #[inline(always)]
    pub(in crate::game) fn mods_ender_chests_changed(&mut self) {}

    #[inline(always)]
    pub(in crate::game) fn mods_changed_level(&mut self, _: ConnectionId) {}

    #[inline(always)]
    pub(in crate::game) fn mods_refuse(&mut self, _: ConnectionId, _: &Serverbound) -> bool {
        false
    }

    #[inline(always)]
    pub(in crate::game) fn mods_allow_chat(&mut self, _: ConnectionId, _: &str) -> bool {
        true
    }

    #[inline(always)]
    pub(in crate::game) fn mods_chat_sent(&mut self, _: ConnectionId, _: &str) {}

    #[inline(always)]
    pub(in crate::game) fn mods_deliver_chat(&mut self, _: ConnectionId, _: &PlayerChatMessage, _: &ChatTypeBinding, _: bool) -> bool {
        false
    }
}

#[inline(always)]
pub(in crate::game) fn command_tree(vanilla: &'static [u8], _: u8, _: (u128, &str)) -> Cow<'static, [u8]> {
    Cow::Borrowed(vanilla)
}

/// A block a player broke, for `PlayerBlockBreakEvents.AFTER`.
#[inline(always)]
pub(in crate::game) fn block_broken(_: u128, _: usize, _: [i32; 3], _: calcite_data::BlockState) {}

#[inline(always)]
pub(in crate::game) fn block_like(block: calcite_data::Block) -> calcite_data::Block {
    block
}

#[inline(always)]
pub(in crate::game) fn minecart_max_speed(base: f64, _: &super::entities::Entity, _: &crate::world::World, _: usize) -> f64 {
    base
}

#[inline(always)]
pub(in crate::game) fn powered_rail_push(_: calcite_data::BlockState, push: f64) -> f64 {
    push
}
