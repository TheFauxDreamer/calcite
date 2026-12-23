use std::collections::HashMap;
use std::sync::OnceLock;

use calcite_java::{grown_capacity, hash_map_order_in, identifier_hash};

use crate::reader::{DecodeError, MAX_STRING, Reader};

pub(crate) const BRAND_CHANNEL: &str = "minecraft:brand";
const MOD_LIST_CHANNEL: &str = "minecraft:mod_list";
const MAX_DISCARDED_PAYLOAD: usize = 32767;
const MAX_MOD_ENTRIES: usize = 8192;
const MAX_MOD_ID_LENGTH: usize = 256;
const MAX_MOD_PROPERTIES: usize = 32;
const MAX_PROPERTY_ID_LENGTH: usize = 64;
const MAX_PROPERTY_LENGTH: usize = 128;

pub type ModProperties = Vec<(String, String)>;

/// Channels whose payloads reach the game rather than being dropped, because a server-side mod listens on them.
static KEPT: OnceLock<Vec<String>> = OnceLock::new();

/// Keeps the payloads of these channels in play, as [`Payload::Kept`]. Set once, before players join; without it
/// every unknown channel is dropped, as vanilla does.
pub fn keep_channels(channels: Vec<String>) {
    let _ = KEPT.set(channels);
}

/// Channels whose payloads are kept during configuration, where Fabric's registry sync runs.
static KEPT_CONFIGURATION: OnceLock<Vec<String>> = OnceLock::new();

/// Keeps the payloads of these channels during configuration, as [`Payload::Kept`]. Set once, before players join.
pub fn keep_configuration_channels(channels: Vec<String>) {
    let _ = KEPT_CONFIGURATION.set(channels);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Payload {
    Brand(String),
    ModList(Vec<(String, ModProperties)>),
    Discarded,
    Kept { channel: String, data: Vec<u8> },
}

pub(crate) fn read(reader: &mut Reader) -> Result<Payload, DecodeError> {
    read_keeping(reader, KEPT.get())
}

fn read_keeping(reader: &mut Reader, kept: Option<&Vec<String>>) -> Result<Payload, DecodeError> {
    let channel = reader.identifier()?;
    match channel.as_str() {
        BRAND_CHANNEL => Ok(Payload::Brand(reader.utf(MAX_STRING)?)),
        MOD_LIST_CHANNEL => Ok(Payload::ModList(read_map(reader, MAX_MOD_ENTRIES, MAX_MOD_ID_LENGTH, |reader| {
            read_map(reader, MAX_MOD_PROPERTIES, MAX_PROPERTY_ID_LENGTH, |reader| reader.utf(MAX_PROPERTY_LENGTH))
        })?)),
        _ => {
            let data = reader.rest();
            if data.len() > MAX_DISCARDED_PAYLOAD {
                return Err(DecodeError::TooLarge);
            }
            if kept.is_some_and(|kept| kept.contains(&channel)) {
                return Ok(Payload::Kept { channel, data: data.to_vec() });
            }
            Ok(Payload::Discarded)
        }
    }
}

/// A payload during configuration, where only the channels of Fabric's handshake are kept.
pub(crate) fn read_configuration(reader: &mut Reader) -> Result<Payload, DecodeError> {
    read_keeping(reader, KEPT_CONFIGURATION.get())
}

fn read_map<T>(
    reader: &mut Reader,
    max: usize,
    key_length: usize,
    mut value: impl FnMut(&mut Reader) -> Result<T, DecodeError>,
) -> Result<Vec<(String, T)>, DecodeError> {
    let count = reader.length(max)?;
    let mut entries: Vec<(String, T)> = Vec::with_capacity(count);
    let mut slots: HashMap<String, usize> = HashMap::with_capacity(count);
    for _ in 0..count {
        let key = reader.identifier_within(key_length)?;
        let read = value(reader)?;
        match slots.get(&key) {
            Some(&slot) => entries[slot].1 = read,
            None => {
                slots.insert(key.clone(), entries.len());
                entries.push((key, read));
            }
        }
    }
    let hashes: Vec<i32> = entries.iter().map(|(key, _)| identifier_hash(key)).collect();
    let order = hash_map_order_in(&hashes, grown_capacity(count.max(1).next_power_of_two(), entries.len()));
    let mut taken: Vec<Option<(String, T)>> = entries.into_iter().map(Some).collect();
    Ok(order.into_iter().filter_map(|index| taken[index].take()).collect())
}
