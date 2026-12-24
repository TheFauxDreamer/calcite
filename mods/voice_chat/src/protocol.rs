//! The packets on the game connection, as `NetManager` registers them: each on its own `voicechat:` channel.

use crate::buf::{Malformed, Reader, Writer};
use crate::config::{Codec, ServerConfig};

pub const SECRET: &str = "voicechat:secret";
pub const STATE: &str = "voicechat:state";
pub const STATES: &str = "voicechat:states";
pub const REMOVE_STATE: &str = "voicechat:remove_state";
pub const ADD_GROUP: &str = "voicechat:add_group";
pub const REMOVE_GROUP: &str = "voicechat:remove_group";
pub const JOINED_GROUP: &str = "voicechat:joined_group";
pub const UPDATE_STATE: &str = "voicechat:update_state";
pub const REQUEST_SECRET: &str = "voicechat:request_secret";
pub const SET_GROUP: &str = "voicechat:set_group";
pub const CREATE_GROUP: &str = "voicechat:create_group";
pub const LEAVE_GROUP: &str = "voicechat:leave_group";
/// The serverbound channels, in the order `NetManager.init` registers them.
pub const SERVERBOUND: [&str; 5] = [UPDATE_STATE, REQUEST_SECRET, SET_GROUP, CREATE_GROUP, LEAVE_GROUP];
/// `MAX_GROUP_NAME_LENGTH`, which the group packets also give passwords.
pub const GROUP_TEXT_LENGTH: usize = 24;
const JOIN_PASSWORD_LENGTH: usize = 512;

/// `PlayerState`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerState {
    pub uuid: u128,
    pub name: String,
    pub disabled: bool,
    pub disconnected: bool,
    pub group: Option<u128>,
}

impl PlayerState {
    /// `PlayerStateManager.defaultDisconnectedState`.
    pub fn disconnected(uuid: u128, name: &str) -> PlayerState {
        PlayerState { uuid, name: name.to_owned(), disabled: false, disconnected: true, group: None }
    }

    fn write(&self, out: &mut Writer) {
        out.boolean(self.disabled).boolean(self.disconnected).uuid(self.uuid).utf(&self.name).boolean(self.group.is_some());
        if let Some(group) = self.group {
            out.uuid(group);
        }
    }

    /// `toString`, as the mod's debug lines print it.
    pub fn describe(&self) -> String {
        format!(
            "{{disabled={}, disconnected={}, uuid={}, name={}, group={}}}",
            self.disabled,
            self.disconnected,
            calcite_java::uuid::uuid_to_string(self.uuid),
            self.name,
            self.group.map_or_else(|| "null".to_owned(), calcite_java::uuid::uuid_to_string)
        )
    }
}

/// `Group.Type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupType {
    Normal,
    Open,
    Isolated,
}

impl GroupType {
    /// `GroupImpl.TypeImpl.fromInt`: anything but 1 and 2 is a normal group.
    pub fn from_short(value: i16) -> GroupType {
        match value {
            1 => GroupType::Open,
            2 => GroupType::Isolated,
            _ => GroupType::Normal,
        }
    }

    fn to_short(self) -> i16 {
        match self {
            GroupType::Normal => 0,
            GroupType::Open => 1,
            GroupType::Isolated => 2,
        }
    }
}

/// `Group`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub id: u128,
    pub name: String,
    pub password: Option<String>,
    pub persistent: bool,
    pub hidden: bool,
    pub kind: GroupType,
}

/// `SecretPacket`.
pub fn secret(secret: &[u8; 16], port: i32, player: u128, config: &ServerConfig, voice_host: &str) -> Vec<u8> {
    let mut out = Writer::new();
    out.raw(secret)
        .int(port)
        .uuid(player)
        .byte(Codec::ordinal(config.codec))
        .int(config.mtu_size)
        .double(config.max_voice_distance)
        .int(config.keep_alive)
        .boolean(config.enable_groups)
        .utf(voice_host)
        .boolean(config.allow_recording);
    out.finish()
}

/// `PlayerStatePacket`.
pub fn state(state: &PlayerState) -> Vec<u8> {
    let mut out = Writer::new();
    state.write(&mut out);
    out.finish()
}

/// `PlayerStatesPacket`.
pub fn states(states: &[PlayerState]) -> Vec<u8> {
    let mut out = Writer::new();
    out.int(states.len() as i32);
    for state in states {
        state.write(&mut out);
    }
    out.finish()
}

/// `RemovePlayerStatePacket` and `RemoveGroupPacket`: one UUID.
pub fn uuid(id: u128) -> Vec<u8> {
    let mut out = Writer::new();
    out.uuid(id);
    out.finish()
}

/// `AddGroupPacket`: the group as `ClientGroup` writes it.
pub fn add_group(group: &Group) -> Vec<u8> {
    let mut out = Writer::new();
    out.uuid(group.id)
        .utf(&group.name)
        .boolean(group.password.is_some())
        .boolean(group.persistent)
        .boolean(group.hidden)
        .short(group.kind.to_short());
    out.finish()
}

/// `JoinedGroupPacket`.
pub fn joined_group(group: Option<u128>, wrong_password: bool) -> Vec<u8> {
    let mut out = Writer::new();
    out.boolean(group.is_some());
    if let Some(group) = group {
        out.uuid(group);
    }
    out.boolean(wrong_password);
    out.finish()
}

/// A serverbound packet, read as its codec reads it: every byte must be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Serverbound {
    UpdateState { disabled: bool },
    RequestSecret { compatibility: i32 },
    SetGroup { group: u128, password: Option<String> },
    CreateGroup { name: String, password: Option<String>, kind: GroupType },
    LeaveGroup,
}

/// Why a payload was refused, as vanilla's decoder puts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    Malformed,
    Extra(usize),
}

impl Serverbound {
    pub fn read(channel: &str, data: &[u8]) -> Result<Serverbound, Refused> {
        let mut reader = Reader::new(data);
        let packet = Serverbound::fields(channel, &mut reader).map_err(|Malformed| Refused::Malformed)?;
        match reader.remaining() {
            0 => Ok(packet),
            extra => Err(Refused::Extra(extra)),
        }
    }

    fn fields(channel: &str, reader: &mut Reader) -> Result<Serverbound, Malformed> {
        Ok(match channel {
            UPDATE_STATE => Serverbound::UpdateState { disabled: reader.boolean()? },
            REQUEST_SECRET => Serverbound::RequestSecret { compatibility: reader.int()? },
            SET_GROUP => {
                let group = reader.uuid()?;
                let password = if reader.boolean()? { Some(reader.utf(JOIN_PASSWORD_LENGTH)?) } else { None };
                Serverbound::SetGroup { group, password }
            }
            CREATE_GROUP => {
                let name = reader.utf(GROUP_TEXT_LENGTH)?;
                let password = if reader.boolean()? { Some(reader.utf(GROUP_TEXT_LENGTH)?) } else { None };
                Serverbound::CreateGroup { name, password, kind: GroupType::from_short(reader.short()?) }
            }
            LEAVE_GROUP => Serverbound::LeaveGroup,
            _ => return Err(Malformed),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serverbound_packets_use_every_byte() {
        let mut out = Writer::new();
        out.uuid(5).boolean(true).utf("pw");
        assert_eq!(Serverbound::read(SET_GROUP, &out.finish()), Ok(Serverbound::SetGroup { group: 5, password: Some("pw".to_owned()) }));
        assert_eq!(Serverbound::read(UPDATE_STATE, &[1, 0]), Err(Refused::Extra(1)));
        assert_eq!(Serverbound::read(REQUEST_SECRET, &[0, 0]), Err(Refused::Malformed));
        assert_eq!(Serverbound::read(LEAVE_GROUP, &[]), Ok(Serverbound::LeaveGroup));
    }

    #[test]
    fn states_are_written_as_the_mod_writes_them() {
        let state = PlayerState { uuid: 1, name: "A".to_owned(), disabled: true, disconnected: false, group: Some(2) };
        let mut expected = vec![1, 0];
        expected.extend_from_slice(&1u128.to_be_bytes());
        expected.extend_from_slice(&[1, b'A', 1]);
        expected.extend_from_slice(&2u128.to_be_bytes());
        assert_eq!(super::state(&state), expected);
    }
}
