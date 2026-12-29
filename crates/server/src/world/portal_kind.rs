use std::sync::LazyLock;

use calcite_data::{Block, BlockState};

use super::blocks::named;
use super::modded::betterend::END_PORTAL;
use super::portal::AETHER_PORTAL;

pub const OVERWORLD: &str = "minecraft:overworld";
pub const NETHER: &str = "minecraft:the_nether";
pub const END: &str = "minecraft:the_end";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PortalKind {
    Nether,
    End,
    Gateway,
    /// The Aether's (`AetherPortalBlock`), in a modpack build that has it.
    Aether,
    /// Better End's (`EndPortalBlock`), likewise.
    Eternal,
}

impl PortalKind {
    /// A mod's portal turns its traveller and their motion itself, where the Nether's leaves that to the teleport.
    pub fn turns_traveler(self) -> bool {
        matches!(self, PortalKind::Aether | PortalKind::Eternal)
    }
}

static KINDS: LazyLock<Vec<(Block, PortalKind)>> = LazyLock::new(|| {
    let mut kinds = vec![
        (named("minecraft:nether_portal"), PortalKind::Nether),
        (named("minecraft:end_portal"), PortalKind::End),
        (named("minecraft:end_gateway"), PortalKind::Gateway),
    ];
    kinds.extend(AETHER_PORTAL.as_ref().map(|family| (family.portal, PortalKind::Aether)));
    kinds.extend(Block::from_name(END_PORTAL).map(|portal| (portal, PortalKind::Eternal)));
    kinds
});

pub fn portal_kind(state: BlockState) -> Option<PortalKind> {
    KINDS.iter().find(|(block, _)| *block == state.block()).map(|(_, kind)| *kind)
}

pub fn resets_player_fall(state: BlockState, instant_nether_portals: bool) -> bool {
    match portal_kind(state) {
        Some(PortalKind::Nether) => instant_nether_portals,
        Some(PortalKind::End | PortalKind::Gateway) => true,
        // `ServerPlayer.isFallDamageResettingPortal` only knows vanilla's.
        Some(PortalKind::Aether | PortalKind::Eternal) | None => false,
    }
}
