//! The packets on XaeroLib's channel, `xaerolib:main`. Each payload is a packet index (`PacketRegister`,
//! `ConfigPacketRegister`), then the packet: mostly NBT as `FriendlyByteBuf.writeNbt` writes it.

use calcite_mod_api::nbt::{self, Accounter, Compound, Tag};

pub const CHANNEL: &str = "xaerolib:main";

pub const SERVER_HANDSHAKE: u8 = 0;
pub const DIMENSION_HANDSHAKE: u8 = 1;
pub const CONFIG_CHANNEL: u8 = 2;
pub const ENFORCED_CONFIG: u8 = 3;
pub const PROFILE_EDIT: u8 = 4;
pub const PROFILE_INFO: u8 = 5;
pub const PROFILE_REQUEST: u8 = 6;
pub const PROFILE_DELETE: u8 = 7;
pub const PROFILE_CREATE: u8 = 8;

/// `NbtAccounter.create(65536)`, which the small serverbound packets read with.
const SMALL: u64 = 65536;
/// `NbtAccounter.create(8388608)`, for a profile edit.
const EDIT: u64 = 8_388_608;
/// `NbtAccounter.unlimitedHeap()`.
const UNLIMITED: u64 = i64::MAX as u64;

/// A packet with NBT: its index, then the compound in the order a Java `CompoundTag` writes it.
pub fn with_nbt(index: u8, compound: Compound) -> Vec<u8> {
    let mut data = vec![index];
    nbt::write_any(Some(&Tag::Compound(compound).into_java_order()), &mut data);
    data
}

/// Packets with a lone `1` byte: the two handshakes.
pub fn byte_packet(index: u8) -> Vec<u8> {
    vec![index, 1]
}

/// `ConfigChannelPacket`: the config channel the packets after it are about.
pub fn config_channel(channel: &str) -> Vec<u8> {
    with_nbt(CONFIG_CHANNEL, [("c".to_owned(), Tag::String(channel.to_owned()))].into_iter().collect())
}

/// The options of `AbstractConfigPacket`, each holding its value's NBT, or an empty compound for no value.
pub fn option_entries(entries: Vec<(&str, Option<Tag>)>) -> Compound {
    entries.into_iter().map(|(id, tag)| (id.to_owned(), tag.unwrap_or_else(|| Tag::Compound(Compound::new())))).collect()
}

/// `ClientboundEnforcedConfigPacket`.
pub fn enforced_config(entries: Compound, reset: bool) -> Vec<u8> {
    let mut compound = Compound::new();
    compound.insert("o".to_owned(), Tag::Compound(entries));
    compound.insert("r".to_owned(), Tag::Byte(i8::from(reset)));
    with_nbt(ENFORCED_CONFIG, compound)
}

/// `ConfigProfileEditPacket`, as the server sends a profile to its editor.
pub fn profile_edit(profile: &str, entries: Compound) -> Vec<u8> {
    let mut compound = Compound::new();
    compound.insert("o".to_owned(), Tag::Compound(entries));
    compound.insert("i".to_owned(), Tag::String(profile.to_owned()));
    with_nbt(PROFILE_EDIT, compound)
}

/// `ConfigProfileInfoPacket`: profiles' ids and names, maybe the default enforced profile, and whether the list
/// replaces the client's.
pub fn profile_info(entries: &[(String, String)], default: Option<&str>, reset: bool) -> Vec<u8> {
    let mut compound = Compound::new();
    let list = entries
        .iter()
        .map(|(id, name)| {
            let mut entry = Compound::new();
            entry.insert("i".to_owned(), Tag::String(id.clone()));
            entry.insert("n".to_owned(), Tag::String(name.clone()));
            Tag::Compound(entry)
        })
        .collect();
    compound.insert("e".to_owned(), Tag::List(list));
    if let Some(default) = default {
        compound.insert("d".to_owned(), Tag::String(default.to_owned()));
    }
    compound.insert("r".to_owned(), Tag::Byte(i8::from(reset)));
    with_nbt(PROFILE_INFO, compound)
}

/// `ConfigProfileDeletePacket`.
pub fn profile_delete(profile: &str) -> Vec<u8> {
    with_nbt(PROFILE_DELETE, [("i".to_owned(), Tag::String(profile.to_owned()))].into_iter().collect())
}

/// A packet a client sent on the channel. Each read the original catches comes back as `None`: its handler then gets
/// `null`, and does nothing with it but forget the channel, for a `ConfigChannelPacket`.
#[derive(Debug, Clone, PartialEq)]
pub enum Serverbound {
    ConfigChannel(Option<String>),
    ProfileRequest(Option<String>),
    ProfileEdit(Option<(String, Compound)>),
    ProfileInfo(Option<(Vec<(String, String)>, Option<String>)>),
    ProfileDelete(Option<String>),
    ProfileCreate(Option<(String, String, String)>),
    /// A packet the server only sends, which the client has no business sending back: ignored.
    ClientOnly,
}

/// Reads a payload: nothing for an empty one or an index no packet has.
pub fn read(data: &[u8]) -> Option<Serverbound> {
    let (&index, rest) = data.split_first()?;
    Some(match index {
        SERVER_HANDSHAKE | DIMENSION_HANDSHAKE | ENFORCED_CONFIG => Serverbound::ClientOnly,
        CONFIG_CHANNEL => Serverbound::ConfigChannel(compound(rest, SMALL).and_then(|tag| crate::java::parse_identifier(&string_or(&tag, "c")).ok())),
        PROFILE_REQUEST => Serverbound::ProfileRequest(compound(rest, SMALL).map(|tag| string_or(&tag, "i"))),
        PROFILE_EDIT => Serverbound::ProfileEdit(compound(rest, EDIT).map(|tag| {
            let options = match tag.get("o") {
                Some(Tag::Compound(options)) => options.clone(),
                _ => Compound::new(),
            };
            (string_or(&tag, "i"), options)
        })),
        PROFILE_INFO => Serverbound::ProfileInfo(compound(rest, UNLIMITED).and_then(|tag| {
            let mut entries = Vec::new();
            if let Some(Tag::List(list)) = tag.get("e") {
                for entry in list {
                    let Tag::Compound(entry) = entry else {
                        return None;
                    };
                    entries.push((string_or(entry, "i"), string_or(entry, "n")));
                }
            }
            let default = match tag.get("d") {
                Some(Tag::String(default)) => Some(default.clone()),
                _ => None,
            };
            Some((entries, default))
        })),
        PROFILE_DELETE => Serverbound::ProfileDelete(compound(rest, SMALL).map(|tag| string_or(&tag, "i"))),
        PROFILE_CREATE => Serverbound::ProfileCreate(compound(rest, UNLIMITED).map(|tag| (string_or(&tag, "i"), string_or(&tag, "n"), string_or(&tag, "c")))),
        _ => return None,
    })
}

/// `readNbt` cast to a `CompoundTag`, or nothing where that throws or reads a null.
fn compound(data: &[u8], quota: u64) -> Option<Compound> {
    match nbt::read_any_prefix(data, &mut Accounter::new(quota)) {
        Ok((Some(Tag::Compound(compound)), _)) => Some(compound),
        _ => None,
    }
}

/// `CompoundTag.getStringOr(key, "")`.
fn string_or(compound: &Compound, key: &str) -> String {
    match compound.get(key) {
        Some(Tag::String(text)) => text.clone(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn packets_match_what_fabric_sent() {
        assert_eq!(hex(&config_channel("xaerolib:main")), "020a08000163000d786165726f6c69623a6d61696e00");
        let info = profile_info(&[("default".to_owned(), "Default".to_owned())], Some("default"), true);
        assert_eq!(hex(&info), "050a010001720108000164000764656661756c74090001650a0000000108000169000764656661756c740800016e000744656661756c740000");
        assert_eq!(hex(&profile_info(&[], None, true)), "050a010001720109000165000000000000");
        let name = option_entries(vec![("profile_name", Some(Tag::String("Default".to_owned())))]);
        assert_eq!(hex(&enforced_config(name.clone(), true)), "030a01000172010a00016f08000c70726f66696c655f6e616d65000744656661756c740000");
        assert_eq!(hex(&profile_edit("default", name)), "040a08000169000764656661756c740a00016f08000c70726f66696c655f6e616d65000744656661756c740000");
    }

    #[test]
    fn serverbound_packets_read_back() {
        let request = with_nbt(PROFILE_REQUEST, [("i".to_owned(), Tag::String("default".to_owned()))].into_iter().collect());
        assert_eq!(read(&request), Some(Serverbound::ProfileRequest(Some("default".to_owned()))));
        assert_eq!(read(&config_channel("xaerominimap:main")), Some(Serverbound::ConfigChannel(Some("xaerominimap:main".to_owned()))));
        assert_eq!(read(&[PROFILE_REQUEST, 8]), Some(Serverbound::ProfileRequest(None)));
        assert_eq!(read(&[]), None);
        assert_eq!(read(&[42]), None);
    }
}
