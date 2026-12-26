//! Fabric API's recipe sync (`RecipeSyncImpl`): the recipes whose serializers a mod marked for it, sent as a player
//! joins and after a reload.

const CHANNEL: &str = "fabric:recipe_sync";
/// The channel a Fabric client names the recipe serializers on that its mods want, during configuration.
pub const SUPPORTED: &str = "fabric:recipe_sync/supported_serializers";
const MAX_NAME: usize = 32767;

/// `ServerboundSupportedRecipeSerializersPayload`.
pub fn supported(data: &[u8]) -> Vec<String> {
    let mut reader = calcite_protocol::Reader::new(data);
    let count = reader.varint().unwrap_or(0);
    (0..count).map_while(|_| reader.utf(MAX_NAME).ok().map(|name| name.to_string())).collect()
}

/// The packet for a client that takes these serializers, or `None` when no mod has a recipe to send it.
pub fn packet(supported: &[String]) -> Option<Vec<u8>> {
    let body = calcite_recipes::synced(&calcite_data::recipes(), supported)?;
    let mut packet = calcite_protocol::PacketWriter::new(calcite_data::packets::play::clientbound::CUSTOM_PAYLOAD);
    packet.utf(CHANNEL, 32767).expect("the channel is short");
    Some(packet.bytes(&body).finish())
}
