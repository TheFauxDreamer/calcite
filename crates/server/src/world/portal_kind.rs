use std::sync::LazyLock;

use calcite_data::{Block, BlockState};

use super::blocks::named;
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
}

static KINDS: LazyLock<Vec<(Block, PortalKind)>> = LazyLock::new(|| {
    let mut kinds = vec![
        (named("minecraft:nether_portal"), PortalKind::Nether),
        (named("minecraft:end_portal"), PortalKind::End),
        (named("minecraft:end_gateway"), PortalKind::Gateway),
    ];
    kinds.extend(AETHER_PORTAL.as_ref().map(|family| (family.portal, PortalKind::Aether)));
    kinds
});

pub fn portal_kind(state: BlockState) -> Option<PortalKind> {
    KINDS.iter().find(|(block, _)| *block == state.block()).map(|(_, kind)| *kind)
}

pub fn resets_player_fall(state: BlockState, instant_nether_portals: bool) -> bool {
    match portal_kind(state) {
        Some(PortalKind::Nether) => instant_nether_portals,
        Some(PortalKind::End | PortalKind::Gateway) => true,
        // It never takes less than a tick.
        Some(PortalKind::Aether) | None => false,
    }
}
