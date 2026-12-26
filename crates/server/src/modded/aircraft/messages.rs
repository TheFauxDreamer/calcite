//! Immersive Aircraft's network messages (`cobalt.network.NetworkHandler` and `network/`), each on a channel of its own.

use calcite_data::packets::play::clientbound::CUSTOM_PAYLOAD;
use calcite_items::ItemStack;
use calcite_protocol::{DecodeError, PacketWriter, Reader};

use super::data::{MOUNT_TYPES, Registry, STAT_ORDER, STATS, SlotKind, Vehicle, stat_name};
use super::item_name;

const MAX_TEXT: usize = 32767;
const AIRCRAFT_DATA: &str = "immersive_aircraft:aircraft_data";
const FIRE_RESPONSE: &str = "immersive_aircraft:fire_response";
const INVENTORY_UPDATE: &str = "immersive_aircraft:inventory_update";
const OPEN_GUI: &str = "immersive_aircraft:open_gui";
const VEHICLE_UPGRADES: &str = "immersive_aircraft:vehicle_upgrades";
const COLLISION: &str = "immersive_aircraft:collision";
const COMMAND: &str = "immersive_aircraft:command";
const ENGINE_POWER: &str = "immersive_aircraft:engine_power";
const PILOT_INPUT: &str = "immersive_aircraft:pilot_input";
const FIRE: &str = "immersive_aircraft:fire";
const CHANGE_SEAT: &str = "immersive_aircraft:change_seat";
const INVENTORY: &str = "immersive_aircraft:inventory";

/// The channels the mod listens on, in the order it registers them.
pub const SERVERBOUND: [&str; 7] = [COLLISION, COMMAND, ENGINE_POWER, PILOT_INPUT, FIRE, CHANGE_SEAT, INVENTORY];

/// `CommandMessage.Key`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Dismount,
    Inventory,
    Boost,
    Damage,
}

const COMMANDS: [Command; 4] = [Command::Dismount, Command::Inventory, Command::Boost, Command::Damage];

#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    Collision(f32),
    Command(Command, [f64; 3]),
    EnginePower(f32),
    PilotInput { vehicle: i32, input: [f32; 3] },
    Fire { slot: i32, index: i32, direction: [f32; 3] },
    ChangeSeat { vehicle: i32, seat: i32 },
    Inventory(i32),
}

/// Whether a channel is one of the mod's own.
pub fn listens(channel: &str) -> bool {
    SERVERBOUND.contains(&channel)
}

pub fn read(channel: &str, data: &[u8]) -> Result<Option<Message>, DecodeError> {
    let mut reader = Reader::new(data);
    let message = match channel {
        COLLISION => Message::Collision(reader.f32()?),
        COMMAND => {
            let key = reader.i32()?;
            let velocity = [reader.f64()?, reader.f64()?, reader.f64()?];
            let key = usize::try_from(key).ok().and_then(|key| COMMANDS.get(key)).ok_or(DecodeError::BadEnum)?;
            Message::Command(*key, velocity)
        }
        ENGINE_POWER => Message::EnginePower(reader.f32()?),
        PILOT_INPUT => Message::PilotInput { vehicle: reader.varint()?, input: [reader.f32()?, reader.f32()?, reader.f32()?] },
        FIRE => Message::Fire { slot: reader.i32()?, index: reader.i32()?, direction: [reader.f32()?, reader.f32()?, reader.f32()?] },
        CHANGE_SEAT => Message::ChangeSeat { vehicle: reader.varint()?, seat: reader.varint()? },
        INVENTORY => Message::Inventory(reader.i32()?),
        _ => return Ok(None),
    };
    reader.finish()?;
    Ok(Some(message))
}

fn packet(channel: &str) -> PacketWriter {
    let mut packet = PacketWriter::new(CUSTOM_PAYLOAD);
    text(&mut packet, channel);
    packet
}

fn text(packet: &mut PacketWriter, value: &str) {
    if packet.utf(value, MAX_TEXT).is_err() {
        packet.varint(0);
    }
}

fn count(packet: &mut PacketWriter, count: usize) {
    packet.i32(count as i32);
}

/// `OpenGuiRequest`.
pub fn open_gui(vehicle: i32, container: i32) -> Vec<u8> {
    packet(OPEN_GUI).i32(vehicle).i32(container).finish()
}

/// `InventoryUpdateMessage`.
pub fn inventory_update(vehicle: i32, slot: usize, stack: Option<&ItemStack>) -> Vec<u8> {
    let mut item = Vec::new();
    ItemStack::write_optional(stack, &mut item);
    packet(INVENTORY_UPDATE).i32(vehicle).i32(slot as i32).bytes(&item).finish()
}

/// `FireResponse`.
pub fn fire_response(position: [f32; 3], velocity: [f32; 3]) -> Vec<u8> {
    let mut packet = packet(FIRE_RESPONSE);
    for value in position.into_iter().chain(velocity) {
        packet.f64(f64::from(value));
    }
    packet.finish()
}

/// What Fabric's data pack sync sends a player just before the recipes when they join, and to everyone just before the
/// tags when the data reloads.
pub fn sync_packets() -> [Vec<u8>; 2] {
    let registry = super::data::current();
    [vehicle_upgrades(&registry), aircraft_data(&registry)]
}

/// `VehicleUpgradesMessage`. The mod sends them in the order of a map by identity, which differs on every start.
pub fn vehicle_upgrades(registry: &Registry) -> Vec<u8> {
    let mut packet = packet(VEHICLE_UPGRADES);
    count(&mut packet, registry.upgrades.len());
    for upgrade in &registry.upgrades {
        text(&mut packet, item_name(upgrade.item));
        count(&mut packet, upgrade.stats.len());
        for (stat, value) in &upgrade.stats {
            text(&mut packet, stat_name(*stat));
            packet.f32(*value);
        }
    }
    packet.finish()
}

/// `AircraftDataMessage`.
pub fn aircraft_data(registry: &Registry) -> Vec<u8> {
    let mut packet = packet(AIRCRAFT_DATA);
    count(&mut packet, registry.vehicles.len());
    for (id, vehicle) in &registry.vehicles {
        text(&mut packet, id);
        write_vehicle(&mut packet, vehicle);
    }
    packet.finish()
}

/// `VehicleData.encode`. The mount types are in the order of a map by identity in the mod; here in the enum's.
fn write_vehicle(packet: &mut PacketWriter, vehicle: &Vehicle) {
    let properties = vehicle.properties.unwrap_or([0.0; STATS]);
    count(packet, STATS);
    for &stat in STAT_ORDER.iter() {
        text(packet, stat_name(stat));
        packet.f32(properties[stat]);
    }
    count(packet, vehicle.slots.len());
    for (index, slot) in vehicle.slots.iter().enumerate() {
        text(packet, slot.kind.name());
        packet.i32(index as i32).i32(slot.x).i32(slot.y);
        if let SlotKind::Ingredient { ingredient, limit } = &slot.kind {
            text(packet, &ingredient.written());
            packet.i32(*limit);
        } else if let Some(limit) = slot.kind.typed_limit() {
            packet.i32(limit);
        }
    }
    count(packet, vehicle.rectangles.len());
    for side in vehicle.rectangles.iter().flatten() {
        packet.i32(*side);
    }
    count(packet, vehicle.mounts.len());
    let slots: Vec<i32> = vehicle.mounts.iter().map(|(slot, _)| *slot as i32).collect();
    for index in calcite_java::hash_map_order(&slots) {
        let (slot, mounts) = &vehicle.mounts[index];
        packet.i32(*slot as i32);
        count(packet, MOUNT_TYPES);
        for (kind, mounts) in mounts.iter().enumerate() {
            packet.i32(kind as i32);
            count(packet, mounts.len());
            for mount in mounts {
                for value in mount.transform.floats() {
                    packet.f32(value);
                }
                packet.bool(mount.blocking);
            }
        }
    }
    count(packet, vehicle.seats.len());
    for layout in &vehicle.seats {
        count(packet, layout.len());
        for seat in layout {
            for value in seat.position.into_iter().chain([seat.yaw, seat.pitch, seat.roll]) {
                packet.f32(value);
            }
            packet.varint(seat.posture as i32);
            for value in seat.camera {
                packet.f32(value);
            }
        }
    }
    count(packet, vehicle.shapes.len());
    for shape in &vehicle.shapes {
        for value in [shape.width, shape.height].into_iter().chain(shape.center) {
            packet.f32(value);
        }
    }
    count(packet, vehicle.trails.len());
    for trail in &vehicle.trails {
        for value in trail.floats {
            packet.f32(value);
        }
        packet.i32(trail.length);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_read_as_the_client_writes_them() {
        let mut command = 2i32.to_be_bytes().to_vec();
        for value in [0.5f64, -1.0, 0.0] {
            command.extend(value.to_be_bytes());
        }
        assert_eq!(read(COMMAND, &command), Ok(Some(Message::Command(Command::Boost, [0.5, -1.0, 0.0]))));
        assert_eq!(read(CHANGE_SEAT, &[0x80, 0x01, 0x02]), Ok(Some(Message::ChangeSeat { vehicle: 128, seat: 2 })));
        assert_eq!(read("immersive_aircraft:other", &[]), Ok(None));
    }

    #[test]
    fn unknown_commands_and_cut_messages_are_refused() {
        let mut command = 9i32.to_be_bytes().to_vec();
        command.extend([0; 24]);
        assert!(read(COMMAND, &command).is_err());
        assert!(read(COLLISION, &[0, 0]).is_err());
        assert!(read(COLLISION, &[0; 5]).is_err());
    }
}
