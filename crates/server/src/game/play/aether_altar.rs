//! The Sun Altar, with which those who may set the time of day.

use calcite_nbt::Tag;
use calcite_protocol::PacketWriter;

use super::block_item::Used;
use super::{PlayListener, sleeping};
use crate::game::text::Text;
use crate::game::{Shared, send};
use crate::modded::aether::config::config;
use crate::outbox::Outbox;
use crate::players::sun_altar;
use crate::world::blocks::Pos;

const OPEN_CHANNEL: &str = "aether:open_sun_altar";
const ALTAR: &str = "aether:sun_altar";
const TITLE: &str = "menu.aether.sun_altar";
const NO_PERMISSION: &str = "aether.sun_altar.no_permission";
const IN_CONTROL: &str = "aether.sun_altar.in_control";
const NO_POWER: &str = "aether.sun_altar.no_power";
const OWNER_LEVEL: u8 = 4;
const TICKS_PER_DAY: i32 = 24000;
const OVERWORLD: &str = "minecraft:overworld";
const AETHER: &str = "aether:the_aether";

impl PlayListener {
    /// Whether the player may use Sun Altars at all.
    pub(in crate::game) fn may_use_sun_altars(&self, shared: &Shared) -> bool {
        !config().sun_altar_whitelist || shared.players.op_level(self.profile.id) >= OWNER_LEVEL || sun_altar::contains(self.profile.id)
    }

    /// `SunAltarBlock.useWithoutItem`.
    pub(super) fn use_sun_altar(&self, pos: Pos, commands: &Outbox, shared: &Shared) -> Used {
        let refusal = if !self.may_use_sun_altars(shared) {
            Some(NO_PERMISSION)
        } else if !controls(&shared.world.levels[self.level].name) {
            Some(NO_POWER)
        } else {
            shared.world.aether_day_is_eternal(self.level).then_some(IN_CONTROL)
        };
        if let Some(refusal) = refusal {
            sleeping::overlay(commands, &Text::translatable(refusal, Vec::new()).into_tag());
        } else if let Some(name) = shared.world.levels[self.level].altar_name(pos) {
            let mut packet = PacketWriter::new(calcite_data::packets::play::clientbound::CUSTOM_PAYLOAD);
            packet.utf(OPEN_CHANNEL, 32767).expect("channel names are short");
            send(commands, packet.nbt(&name).i32(TICKS_PER_DAY).finish());
        }
        Used::Success { to_self: false }
    }
}

/// `SunAltarBlock.canControlDimension`.
fn controls(dimension: &str) -> bool {
    config().sun_altar_dimensions.iter().any(|known| known == dimension) || config().sync_aether_time && [OVERWORLD, AETHER].contains(&dimension)
}

impl crate::world::Level {
    /// What the Sun Altar at a place is called, if there is one.
    fn altar_name(&self, pos: Pos) -> Option<Tag> {
        let altar = self.block_entity(pos).filter(|entity| calcite_data::entry_id("minecraft:block_entity_type", ALTAR) == Some(entity.kind as u32))?;
        Some(match altar.custom_name()? {
            Some(name) => crate::game::component::encode(name),
            None => Text::translatable(TITLE, Vec::new()).into_tag(),
        })
    }
}
