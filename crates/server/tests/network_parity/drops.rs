use std::collections::HashSet;

use calcite_data::packets::play::clientbound as play_out;
use calcite_data::registry;
use calcite_protocol::Reader;

use super::consuming::random_volume;
use super::interaction::random_pitch;
use super::mobs::mob_voice;
use super::shriekers::random_position;
use super::normalize::hex;

const SOUND_EVENTS: &str = "minecraft:sound_event";
const ENTITY_TYPES: &str = "minecraft:entity_type";
const ITEM_ENTITY: &str = "minecraft:item";
const EXPERIENCE_ORB: &str = "minecraft:experience_orb";
const PLAYER_ENTITY: &str = "minecraft:player";
const LIGHTNING_BOLT: &str = "minecraft:lightning_bolt";
const FRESH_HEAD_LIMIT: u8 = 5;
const PLAYER_HEAD_FROM_END: usize = 2;
const PICKUP: &str = "minecraft:entity.item.pickup";
const NEUTRAL: i32 = 6;
const RANDOM_SOUND_BYTES: usize = 12;
const RANDOM_VOLUME_BYTES: usize = 16;
const SEED_BYTES: usize = 8;
const POSITION_TAIL_BYTES: usize = 28;
const AFTER_POSITION_BYTES: usize = 16;
const PARTIAL_SCALE: u8 = 4;
const UUID_BYTES: usize = 16;
const PACKED_MOVEMENT_BYTES: usize = 5;
const POSITION_BYTES: usize = 24;
const THROWN: [&str; 13] = [
    "minecraft:arrow",
    "minecraft:trident",
    "minecraft:spectral_arrow",
    "minecraft:snowball",
    "minecraft:ender_pearl",
    "minecraft:experience_bottle",
    "minecraft:splash_potion",
    "minecraft:lingering_potion",
    "minecraft:wind_charge",
    "minecraft:small_fireball",
    "minecraft:fireball",
    "minecraft:fishing_bobber",
    "minecraft:firework_rocket",
];
const ROCKET_LAUNCH: &str = "minecraft:entity.firework_rocket.launch";
const SOUND_POSITION_BYTES: usize = 12;
const BOLT_TAIL_BYTES: usize = 3;

fn entity_type(name: &str) -> usize {
    registry(ENTITY_TYPES)
        .and_then(|types| types.id_of(name))
        .expect("vanilla has this entity type")
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Drops {
    Exact,
    Placed,
    Scattered,
}

pub fn masked_add_entity(packet: &[u8], mut reader: Reader, (items, fresh_heads): (&mut HashSet<i32>, &mut HashSet<i32>), drops: Drops) -> String {
    let entity = reader.varint().expect("entity id");
    reader.bytes(UUID_BYTES).expect("entity uuid");
    let kind = reader.varint().expect("entity type");
    if drops == Drops::Exact && kind as usize != entity_type(LIGHTNING_BOLT) {
        return masked_uuid(packet, kind, Some((entity, fresh_heads)));
    }
    let scattered = drops == Drops::Scattered;
    if THROWN.iter().any(|name| kind as usize == entity_type(name)) {
        items.insert(entity);
        return masked_throw(kind, reader);
    }
    if kind as usize == entity_type(LIGHTNING_BOLT) {
        return masked_bolt(packet);
    }
    let item = kind as usize == entity_type(ITEM_ENTITY);
    if !item && !(scattered && kind as usize == entity_type(EXPERIENCE_ORB)) {
        return masked_uuid(packet, kind, Some((entity, fresh_heads)));
    }
    items.insert(entity);
    let position: Vec<String> = (0..3)
        .map(|_| {
            let axis = reader.f64().expect("position");
            if scattered && item { format!("block {}", axis.floor()) } else { format!("{:016x}", axis.to_bits()) }
        })
        .collect();
    skip_movement(&mut reader);
    let x_rot = reader.u8().expect("x rotation");
    reader.u8().expect("y rotation");
    let head = reader.u8().expect("head rotation");
    let data = reader.varint().expect("spawn data");
    format!(
        "add_entity type {kind} at {} x_rot {x_rot} head {head} data {data}, id uuid movement y_rot masked",
        position.join(",")
    )
}

pub fn spawned_kind(packet: &[u8]) -> i32 {
    let mut reader = Reader::new(packet);
    reader.varint().expect("packet id");
    reader.varint().expect("entity id");
    reader.bytes(UUID_BYTES).expect("entity uuid");
    reader.varint().expect("entity type")
}

pub fn masked_drift(packet: &[u8]) -> String {
    let mut reader = Reader::new(packet);
    reader.varint().expect("packet id");
    let entity = reader.varint().expect("entity id");
    reader.bytes(UUID_BYTES).expect("entity uuid");
    let kind = reader.varint().expect("entity type");
    let position: Vec<String> = (0..3).map(|_| format!("{:016x}", reader.f64().expect("position").to_bits())).collect();
    skip_movement(&mut reader);
    let rest = hex(reader.rest());
    format!("add_entity {entity} type {kind} at {} then {rest}, uuid and movement masked", position.join(","))
}

pub fn masked_scatter(packet: &[u8]) -> String {
    let mut reader = Reader::new(packet);
    reader.varint().expect("packet id");
    let entity = reader.varint().expect("entity id");
    reader.bytes(UUID_BYTES).expect("entity uuid");
    let kind = reader.varint().expect("entity type");
    reader.bytes(POSITION_BYTES).expect("position");
    skip_movement(&mut reader);
    reader.bytes(2).expect("rotation");
    reader.u8().expect("head rotation");
    let data = reader.varint().expect("spawn data");
    format!("add_entity {entity} type {kind} data {data}, uuid position movement rotation head masked")
}

fn skip_movement(reader: &mut Reader) {
    let first = reader.u8().expect("movement");
    if first != 0 {
        reader.bytes(PACKED_MOVEMENT_BYTES).expect("packed movement");
        if first & PARTIAL_SCALE != 0 {
            reader.varint().expect("movement scale");
        }
    }
}

fn masked_throw(kind: i32, mut reader: Reader) -> String {
    let position: Vec<String> = (0..3).map(|_| format!("{:016x}", reader.f64().expect("position").to_bits())).collect();
    skip_movement(&mut reader);
    reader.bytes(2).expect("rotation");
    let head = reader.u8().expect("head rotation");
    let data = reader.varint().expect("spawn data");
    format!("add_entity thrown type {kind} at {} head {head} data {data}, id uuid movement rotation masked", position.join(","))
}

fn masked_bolt(packet: &[u8]) -> String {
    let tail = packet.len() - BOLT_TAIL_BYTES;
    let mut masked = packet[..tail].to_vec();
    masked.extend_from_slice(&packet[tail + 1..]);
    format!("{} y_rot masked", masked_uuid(&masked, entity_type(LIGHTNING_BOLT) as i32, None))
}

pub fn is_item(kind: i32) -> bool {
    kind as usize == entity_type(ITEM_ENTITY)
}

pub fn is_player(kind: i32) -> bool {
    let player = registry(ENTITY_TYPES)
        .and_then(|types| types.id_of(PLAYER_ENTITY))
        .expect("vanilla has players");
    kind as usize == player
}

fn masked_uuid(packet: &[u8], kind: i32, fresh: Option<(i32, &mut HashSet<i32>)>) -> String {
    if is_player(kind) {
        let (masked, fresh_head) = fresh_player_head(packet);
        if let (true, Some((entity, fresh_heads))) = (fresh_head, fresh) {
            fresh_heads.insert(entity);
        }
        return masked;
    }
    let mut masked = packet.to_vec();
    let mut reader = Reader::new(packet);
    reader.varint().expect("packet id");
    reader.varint().expect("entity id");
    let start = packet.len() - reader.rest().len();
    masked[start..start + UUID_BYTES].fill(0);
    format!("{} uuid masked", hex(&masked))
}

fn fresh_player_head(packet: &[u8]) -> (String, bool) {
    let head_at = packet.len() - PLAYER_HEAD_FROM_END;
    let (y_rot, head) = (packet[head_at - 1], packet[head_at]);
    if head >= FRESH_HEAD_LIMIT || head == y_rot {
        return (hex(packet), false);
    }
    let mut masked = packet.to_vec();
    masked[head_at] = y_rot;
    (hex(&masked), true)
}

pub fn picks_up(entry: &str) -> bool {
    entry.starts_with(&hex(&[play_out::TAKE_ITEM_ENTITY as u8]))
}

pub fn moves_item(packet: &[u8], items: &HashSet<i32>) -> bool {
    items.contains(&moved_entity(packet))
}

pub fn moved_entity(packet: &[u8]) -> i32 {
    let mut reader = Reader::new(packet);
    reader.varint().expect("packet id");
    reader.varint().expect("entity id")
}

pub fn removes_only_lightning(packet: &[u8], spawned: &[(i32, i32)]) -> bool {
    let bolt = entity_type(LIGHTNING_BOLT) as i32;
    let mut reader = Reader::new(packet);
    reader.varint().expect("packet id");
    let count = reader.varint().expect("entity count");
    count > 0 && (0..count).all(|_| {
        let id = reader.varint().expect("entity id");
        spawned.iter().rev().find(|(entity, _)| *entity == id).is_some_and(|(_, kind)| *kind == bolt)
    })
}

pub fn masked_remove_entities(packet: &[u8], mut reader: Reader, items: &HashSet<i32>) -> String {
    let count = reader.varint().expect("entity count");
    let ids: Vec<i32> = (0..count).map(|_| reader.varint().expect("entity id")).collect();
    if !ids.iter().any(|id| items.contains(id)) {
        return hex(packet);
    }
    let shown: Vec<String> = ids
        .iter()
        .map(|id| if items.contains(id) { "item".to_owned() } else { id.to_string() })
        .collect();
    format!("remove_entities {}", shown.join(","))
}

pub fn masked_entity_sound(packet: &[u8], mut reader: Reader, exact: bool) -> String {
    let holder = reader.varint().expect("sound holder");
    let event = usize::try_from(holder - 1)
        .ok()
        .and_then(|id| registry(SOUND_EVENTS).and_then(|events| events.name_of(id)));
    if event.is_some_and(|event| random_pitch(event) || !exact && mob_voice(event)) {
        return format!("sound_entity {} pitch and seed masked", hex(&packet[..packet.len() - RANDOM_SOUND_BYTES]));
    }
    format!("sound_entity {} seed masked", hex(&packet[..packet.len() - SEED_BYTES]))
}

pub fn masked_sound(packet: &[u8], mut reader: Reader, exact: bool) -> String {
    let pickup = registry(SOUND_EVENTS)
        .and_then(|events| events.id_of(PICKUP))
        .expect("vanilla has the pickup sound") as i32
        + 1;
    let holder = reader.varint().expect("sound holder");
    let event = usize::try_from(holder - 1)
        .ok()
        .and_then(|id| registry(SOUND_EVENTS).and_then(|events| events.name_of(id)));
    if event == Some(ROCKET_LAUNCH) {
        reader.varint().expect("sound source");
        let position = packet.len() - reader.rest().len();
        let after = &packet[position + SOUND_POSITION_BYTES..packet.len() - SEED_BYTES];
        return format!("sound {} position {} seed masked", hex(&packet[..position]), hex(after));
    }
    if event.is_some_and(random_position) {
        let tail = packet.len() - AFTER_POSITION_BYTES;
        return format!("sound {} position masked {}", hex(&packet[..packet.len() - POSITION_TAIL_BYTES]), hex(&packet[tail..tail + 4]));
    }
    let direct = (holder == 0).then(|| reader.identifier().expect("sound id"));
    // An aircraft's weapon draws its pitch from a random of its own, which nothing seeds.
    let shot = event == Some("immersive_aircraft:cannon") || event == Some("minecraft:item.crossbow.shoot") && reader.varint() == Ok(NEUTRAL);
    let random = shot || !exact && (holder == pickup || event.is_some_and(mob_voice)) || event.is_some_and(random_pitch) || direct.as_deref().is_some_and(random_pitch);
    let masked = if !exact && event.is_some_and(random_volume) {
        RANDOM_VOLUME_BYTES
    } else if random {
        RANDOM_SOUND_BYTES
    } else {
        SEED_BYTES
    };
    format!("sound {} masked {masked} bytes", hex(&packet[..packet.len() - masked]))
}
