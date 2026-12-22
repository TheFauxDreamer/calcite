//! Friends & Foes' moobloom variants (`MoobloomVariantManager`, `MoobloomVariant`, `MoobloomVariantsSyncPacket`): the
//! buttercup moobloom, then each `moobloom_variants` file the data packs hold, in the order a Java `HashMap` of their
//! ids gives them. Players get the list on their own channel when they join and when the data reloads.

use std::sync::RwLock;

use calcite_nbt::{Compound, Tag};
use serde_json::Value;

use crate::game::Resources;
use crate::log;

const FOLDER: &str = "moobloom_variants";
const SUFFIX: &str = ".json";
/// `MessageHandler.DEFAULT_CHANNEL`'s id for `MoobloomVariantsSyncPacket`.
pub const CHANNEL: &str = "friendsandfoes:networking/v1/moobloom_variants_sync_packet";

#[derive(Clone, Debug, PartialEq)]
pub struct Variant {
    pub name: String,
    pub flower: String,
    /// The biome tag, without its `#`.
    pub biomes: String,
}

/// `MoobloomVariantManager.DEFAULT_MOOBLOOM_VARIANT`.
pub fn default_variant() -> Variant {
    Variant { name: "buttercup".to_owned(), flower: "friendsandfoes:buttercup".to_owned(), biomes: "friendsandfoes:has_moobloom/any".to_owned() }
}

static VARIANTS: RwLock<Vec<Variant>> = RwLock::new(Vec::new());

/// The variants, the buttercup first.
pub fn variants() -> Vec<Variant> {
    let loaded = VARIANTS.read().expect("the variants lock is never poisoned");
    if loaded.is_empty() { vec![default_variant()] } else { loaded.clone() }
}

/// `MoobloomVariant.CODEC`: a name, a flower block that exists, and a `#` biome tag.
fn parse(text: &str) -> Result<Variant, String> {
    let json: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let field = |name: &str| json.get(name).and_then(Value::as_str).ok_or_else(|| format!("No key {name} in MapLike[{json}]"));
    let name = field("name")?.to_owned();
    let flower = calcite_data::identifier::read(field("flower_block")?).map_err(|error| error.to_string())?;
    if calcite_data::Block::from_name(&flower).is_none() {
        return Err(format!("Unknown registry key in ResourceKey[minecraft:root / minecraft:block]: {flower}"));
    }
    let biomes = field("biomes")?;
    let biomes = biomes.strip_prefix('#').ok_or_else(|| format!("Not a tag id: {biomes}"))?;
    let biomes = calcite_data::identifier::read(biomes).map_err(|error| error.to_string())?;
    Ok(Variant { name, flower, biomes })
}

/// The reload listener: prepare, then apply, which logs how many there are.
pub fn load(resources: &Resources, thread: &str) {
    let mut parsed: Vec<(String, Variant)> = Vec::new();
    for (location, resource) in resources.list(FOLDER, SUFFIX, thread) {
        let Some(id) = location.strip(FOLDER, SUFFIX) else {
            continue;
        };
        let text = match resource.bytes() {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(error) => {
                log::error_from(thread, &format!("Couldn't parse data file '{id}' from '{location}'\n{error}"));
                continue;
            }
        };
        match parse(&text) {
            Ok(variant) => parsed.push((id, variant)),
            Err(error) => log::error_from(thread, &format!("Couldn't parse data file '{id}' from '{location}': {error}")),
        }
    }
    let hashes: Vec<i32> = parsed.iter().map(|(id, _)| calcite_java::identifier_hash(id)).collect();
    let mut variants = vec![default_variant()];
    variants.extend(calcite_java::hash_map_order(&hashes).into_iter().map(|index| parsed[index].1.clone()));
    log::info_from(thread, &format!("Loaded {} moobloom variants", variants.len()));
    *VARIANTS.write().expect("the variants lock is never poisoned") = variants;
}

/// The play packet with the variants (`MoobloomVariantsSyncPacket.sendToClient`), which Fabric's data pack sync sends
/// to a player just before the recipes when they join, and to everyone just before the tags when the data reloads.
pub fn sync_packet() -> Vec<u8> {
    let mut packet = calcite_protocol::PacketWriter::new(calcite_data::packets::play::clientbound::CUSTOM_PAYLOAD);
    packet.utf(CHANNEL, 32767).expect("the channel is short");
    packet.bytes(&sync_payload()).finish()
}

/// `MoobloomVariantsSyncPacket.Handler.encode`: one compound, its list of variants as the codec writes them.
fn sync_payload() -> Vec<u8> {
    let list = variants()
        .into_iter()
        .map(|variant| {
            let mut entry = Compound::new();
            entry.insert("name".to_owned(), Tag::String(variant.name));
            entry.insert("flower_block".to_owned(), Tag::String(variant.flower));
            entry.insert("biomes".to_owned(), Tag::String(format!("#{}", variant.biomes)));
            Tag::Compound(entry)
        })
        .collect();
    let mut data = Compound::new();
    data.insert("moobloom_variants".to_owned(), Tag::List(list));
    let mut body = Vec::new();
    calcite_nbt::write_any(Some(&Tag::Compound(data).into_java_order()), &mut body);
    body
}
