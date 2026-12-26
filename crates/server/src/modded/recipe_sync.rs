//! Fabric API's recipe sync (`RecipeSyncImpl`): the recipes whose serializers a mod marked for it, sent as a player
//! joins and after a reload.

const CHANNEL: &str = "fabric:recipe_sync";

/// The packet, or `None` when no mod has a recipe to send.
pub fn packet() -> Option<Vec<u8>> {
    let body = calcite_recipes::synced(&calcite_data::recipes())?;
    let mut packet = calcite_protocol::PacketWriter::new(calcite_data::packets::play::clientbound::CUSTOM_PAYLOAD);
    packet.utf(CHANNEL, 32767).expect("the channel is short");
    Some(packet.bytes(&body).finish())
}
