//! The mod hooks when the server is built without the `mods` feature: each does nothing, so the game behaves exactly as
//! upstream Calcite does.

use std::borrow::Cow;

use calcite_protocol::Component;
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
    pub(in crate::game) fn mods_starting(&mut self) {}

    #[inline(always)]
    pub(in crate::game) fn mods_stopped(&mut self) {}

    #[inline(always)]
    pub(in crate::game) fn mods_save(&mut self) {}

    #[inline(always)]
    pub(in crate::game) fn mods_chunk_events(&mut self) {}

    #[inline(always)]
    pub(in crate::game) fn mods_tick_start(&mut self) {}

    #[inline(always)]
    pub(in crate::game) fn mods_tick_end(&mut self) {}

    #[inline(always)]
    pub(in crate::game) fn mods_joined(&mut self, _: ConnectionId) {}

    #[inline(always)]
    pub(in crate::game) fn mods_left(&mut self, _: ConnectionId, _: &PlayListener) {}

    #[inline(always)]
    pub(in crate::game) fn mods_removing(&mut self, _: &PlayListener) {}

    #[inline(always)]
    pub(in crate::game) fn mods_removing_connection(&mut self, _: ConnectionId) {}

    pub(in crate::game) fn mod_message(&mut self, _: u128, _: &calcite_nbt::Tag, _: bool) {}

    #[inline(always)]
    pub(in crate::game) fn mods_ender_chests_changed(&mut self) {}

    #[inline(always)]
    pub(in crate::game) fn mods_changed_level(&mut self, _: ConnectionId) {}

    pub(in crate::game) fn mods_send_level_info(&mut self, _: ConnectionId) {}

    pub(in crate::game) fn mods_placed(&mut self, _: ConnectionId) {}

    pub(in crate::game) fn mods_player_tick(&mut self, _: ConnectionId) {}

    pub(in crate::game) fn mods_op_changed(&mut self, _: u128) {}

    pub(in crate::game) fn mods_chunks_loaded(&mut self) {}

    pub(in crate::game) fn mods_chunk_housekeeping(&mut self, _: u64) {}

    #[inline(always)]
    pub(in crate::game) fn mods_rewrite(&mut self, _: ConnectionId, packet: Serverbound) -> Option<Serverbound> {
        Some(packet)
    }

    #[inline(always)]
    pub(in crate::game) fn mods_trust_chat(&self) -> bool {
        false
    }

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

    #[inline(always)]
    pub(in crate::game) fn mods_refuse_login(&mut self, _: u128, _: &str) -> Option<Component> {
        None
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

#[inline(always)]
pub(in crate::game) fn orb_loaded(_: &mut crate::game::entities::orb::OrbState, _: &calcite_nbt::Compound) {}

#[inline(always)]
pub(in crate::game) fn orb_saved(_: &crate::game::entities::orb::OrbState) -> Option<(&'static str, calcite_nbt::Tag)> {
    None
}

#[inline(always)]
pub(in crate::game) fn orb_can_merge(_: &crate::game::entities::orb::OrbState, _: &crate::game::entities::orb::OrbState, vanilla: bool) -> bool {
    vanilla
}

#[inline(always)]
pub(in crate::game) fn orb_merge(_: &mut crate::game::entities::orb::OrbState, _: &crate::game::entities::orb::OrbState) -> bool {
    false
}

#[inline(always)]
pub(in crate::game) fn orb_can_join(_: &crate::game::entities::orb::OrbState, _: i32, vanilla: bool) -> bool {
    vanilla
}

#[inline(always)]
pub(in crate::game) fn orb_join(_: &mut crate::game::entities::orb::OrbState, _: i32) -> bool {
    false
}

#[inline(always)]
pub(in crate::game) fn orb_take(_: &mut crate::game::entities::orb::OrbState) -> Option<Vec<i32>> {
    None
}

#[inline(always)]
pub(in crate::game) fn player_damage(_: &mut PlayListener, _: &super::play::DamageSource, amount: f32, _: &mut super::play::Arena) -> f32 {
    amount
}
