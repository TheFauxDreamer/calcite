use calcite_data::packets::play::clientbound as play_out;
use calcite_protocol::Reader;

use super::light_updates;
use super::normalize::hex;

const BLOCK_CHANGE: &str = "block_change ";
const LIGHT: &str = "light";

pub fn is_block_change(id: i32) -> bool {
    id == play_out::BLOCK_UPDATE
        || id == play_out::SECTION_BLOCKS_UPDATE
        || id == play_out::BLOCK_ENTITY_DATA
        || id == play_out::LIGHT_UPDATE
}

pub fn insert(packets: &mut Vec<String>, id: i32, packet: &[u8], mut reader: Reader) {
    let chunk = if id == play_out::LIGHT_UPDATE {
        let x = reader.varint().expect("chunk x");
        (i64::from(x), i64::from(reader.varint().expect("chunk z")))
    } else {
        let packed = reader.i64().expect("block or section position");
        if id == play_out::BLOCK_UPDATE || id == play_out::BLOCK_ENTITY_DATA {
            (packed >> 38 >> 4, (packed << 26) >> 38 >> 4)
        } else {
            (packed >> 42, (packed << 22) >> 42)
        }
    };
    let light = id == play_out::LIGHT_UPDATE;
    let run = packets
        .iter()
        .rposition(|entry| !entry.starts_with(BLOCK_CHANGE))
        .map_or(0, |index| index + 1);
    let shown = if light {
        let prefix = format!("{BLOCK_CHANGE}{} {} {LIGHT}", chunk.0, chunk.1);
        let mut sections = light_updates::sections(reader);
        if let Some(entry) = packets[run..].iter_mut().find(|entry| order_of(entry) == (chunk, true)) {
            let mut merged = light_updates::parse(&entry[prefix.len()..]);
            merged.append(&mut sections);
            *entry = format!("{prefix}{}", light_updates::show(&merged));
            return;
        }
        format!("{prefix}{}", light_updates::show(&sections))
    } else {
        format!("{BLOCK_CHANGE}{} {} {}", chunk.0, chunk.1, hex(packet))
    };
    let position = run + packets[run..].partition_point(|entry| order_of(entry) <= (chunk, light));
    packets.insert(position, shown);
}

fn order_of(entry: &str) -> ((i64, i64), bool) {
    let mut parts = entry[BLOCK_CHANGE.len()..].split(' ');
    let mut next = || {
        parts
            .next()
            .and_then(|part| part.parse().ok())
            .expect("block change entries start with their chunk")
    };
    let chunk = (next(), next());
    (chunk, parts.next().is_some_and(|part| part == LIGHT))
}

pub fn blocks(id: i32, packet: &[u8], mut reader: Reader) -> Vec<String> {
    if id == play_out::BLOCK_ENTITY_DATA {
        return vec![format!("block_entity {}", hex(packet))];
    }
    let packed = reader.i64().expect("block or section position");
    if id == play_out::BLOCK_UPDATE {
        let state = reader.varint().expect("block state");
        return vec![block(packed >> 38, (packed << 52) >> 52, (packed << 26) >> 38, state as i64)];
    }
    let (x, y, z) = (packed >> 42 << 4, (packed << 44) >> 44 << 4, (packed << 22) >> 42 << 4);
    let count = reader.varint().expect("change count");
    (0..count)
        .map(|_| {
            let change = varlong(&mut reader);
            let position = change & SECTION_POSITION_MASK;
            block(x + (position >> 8 & 15), y + (position & 15), z + (position >> 4 & 15), change >> SECTION_POSITION_BITS)
        })
        .collect()
}

/// The last state of each block a burst changed, in place of every one it had on the way.
pub fn keep_outcomes(blocks: &mut Vec<String>) {
    let mut seen = std::collections::HashSet::new();
    let mut kept: Vec<String> = std::mem::take(blocks)
        .into_iter()
        .rev()
        .filter(|entry| match entry.strip_prefix(BLOCK).and_then(|change| change.rsplit_once(' ')) {
            Some((position, _)) => seen.insert(position.to_owned()),
            None => true,
        })
        .collect();
    kept.reverse();
    *blocks = kept;
}

const BLOCK: &str = "block ";
const SECTION_POSITION_BITS: u32 = 12;
const SECTION_POSITION_MASK: i64 = (1 << SECTION_POSITION_BITS) - 1;

fn block(x: i64, y: i64, z: i64, state: i64) -> String {
    format!("{BLOCK}{x} {y} {z} {state}")
}

fn varlong(reader: &mut Reader) -> i64 {
    let mut value = 0u64;
    for index in 0.. {
        let byte = reader.u8().expect("varlong byte");
        value |= u64::from(byte & 0x7f) << (index * 7);
        if byte & 0x80 == 0 {
            break;
        }
    }
    value as i64
}
