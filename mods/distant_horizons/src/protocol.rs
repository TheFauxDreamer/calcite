//! The messages on `distant_horizons:msg` (`MessageRegistry`, `AbstractPluginPacketSender`, `INetworkObject`): a short
//! protocol version, an unsigned short message id, then the message, in Netty's big-endian `ByteBuf` encodings.

/// The payload channel.
pub const CHANNEL: &str = "distant_horizons:msg";
/// `ModInfo.PROTOCOL_VERSION`.
pub const PROTOCOL_VERSION: i16 = 17;

/// A message that could not be read, with what Java throws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Malformed(pub String);

/// Where the payload starts in the packet Netty decodes: the packet id and the channel name.
pub const PAYLOAD_OFFSET: usize = 2 + CHANNEL.len();

pub struct Reader<'a> {
    data: &'a [u8],
    position: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Reader<'a> {
        Reader { data, position: 0 }
    }

    /// Netty's `AbstractByteBuf.toString` for the packet buffer at this point.
    pub fn describe(&self) -> String {
        let end = PAYLOAD_OFFSET + self.data.len();
        format!("AdaptivePoolingAllocator$AdaptiveByteBuf(ridx: {}, widx: {end}, cap: {end})", PAYLOAD_OFFSET + self.position)
    }

    fn underflow(&self, length: usize) -> Malformed {
        let end = PAYLOAD_OFFSET + self.data.len();
        Malformed(format!("java.lang.IndexOutOfBoundsException: readerIndex({}) + length({length}) exceeds writerIndex({end}): {}", PAYLOAD_OFFSET + self.position, self.describe()))
    }

    pub fn remaining(&self) -> usize {
        self.data.len() - self.position
    }

    pub fn take(&mut self, count: usize) -> Result<&'a [u8], Malformed> {
        let end = self.position.checked_add(count).filter(|end| *end <= self.data.len()).ok_or_else(|| self.underflow(count))?;
        let bytes = &self.data[self.position..end];
        self.position = end;
        Ok(bytes)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], Malformed> {
        let mut bytes = [0; N];
        bytes.copy_from_slice(self.take(N)?);
        Ok(bytes)
    }

    pub fn byte(&mut self) -> Result<i8, Malformed> {
        Ok(self.take(1)?[0] as i8)
    }

    pub fn boolean(&mut self) -> Result<bool, Malformed> {
        Ok(self.take(1)?[0] != 0)
    }

    pub fn short(&mut self) -> Result<i16, Malformed> {
        Ok(i16::from_be_bytes(self.array()?))
    }

    pub fn unsigned_short(&mut self) -> Result<u16, Malformed> {
        Ok(u16::from_be_bytes(self.array()?))
    }

    pub fn int(&mut self) -> Result<i32, Malformed> {
        Ok(i32::from_be_bytes(self.array()?))
    }

    pub fn long(&mut self) -> Result<i64, Malformed> {
        Ok(i64::from_be_bytes(self.array()?))
    }

    /// `readString`: an unsigned short byte length, then UTF-8, malformed bytes replaced.
    pub fn string(&mut self) -> Result<String, Malformed> {
        let length = usize::from(self.unsigned_short()?);
        Ok(String::from_utf8_lossy(self.take(length)?).into_owned())
    }

    /// `readOptional`.
    pub fn optional<T>(&mut self, read: impl FnOnce(&mut Reader<'a>) -> Result<T, Malformed>) -> Result<Option<T>, Malformed> {
        if self.boolean()? { read(self).map(Some) } else { Ok(None) }
    }

    /// `readCollection`: an int count, then the items.
    pub fn collection<T>(&mut self, mut read: impl FnMut(&mut Reader<'a>) -> Result<T, Malformed>) -> Result<Vec<T>, Malformed> {
        let count = self.int()?;
        let mut items = Vec::new();
        for _ in 0..count.max(0) {
            items.push(read(self)?);
        }
        Ok(items)
    }
}

#[derive(Default)]
pub struct Writer(Vec<u8>);

impl Writer {
    pub fn new() -> Writer {
        Writer(Vec::new())
    }

    pub fn finish(self) -> Vec<u8> {
        self.0
    }

    pub fn raw(&mut self, bytes: &[u8]) -> &mut Writer {
        self.0.extend_from_slice(bytes);
        self
    }

    pub fn byte(&mut self, value: i8) -> &mut Writer {
        self.raw(&[value as u8])
    }

    pub fn boolean(&mut self, value: bool) -> &mut Writer {
        self.raw(&[u8::from(value)])
    }

    pub fn short(&mut self, value: i16) -> &mut Writer {
        self.raw(&value.to_be_bytes())
    }

    pub fn unsigned_short(&mut self, value: u16) -> &mut Writer {
        self.raw(&value.to_be_bytes())
    }

    pub fn int(&mut self, value: i32) -> &mut Writer {
        self.raw(&value.to_be_bytes())
    }

    pub fn long(&mut self, value: i64) -> &mut Writer {
        self.raw(&value.to_be_bytes())
    }

    /// `writeString`: Java writes the length as a short, so only its low 16 bits.
    pub fn string(&mut self, text: &str) -> &mut Writer {
        self.short(text.len() as i16).raw(text.as_bytes())
    }
}

/// `EDhApiGeneratorPlan`, by ordinal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeneratorPlan {
    SurfaceThenChunks,
    SurfaceOnly,
    ChunksOnly,
    Disabled,
}

impl GeneratorPlan {
    pub const ALL: [GeneratorPlan; 4] = [GeneratorPlan::SurfaceThenChunks, GeneratorPlan::SurfaceOnly, GeneratorPlan::ChunksOnly, GeneratorPlan::Disabled];

    pub fn name(self) -> &'static str {
        match self {
            GeneratorPlan::SurfaceThenChunks => "SURFACE_THEN_CHUNKS",
            GeneratorPlan::SurfaceOnly => "SURFACE_ONLY",
            GeneratorPlan::ChunksOnly => "CHUNKS_ONLY",
            GeneratorPlan::Disabled => "DISABLED",
        }
    }

    pub fn parse(name: &str) -> Option<GeneratorPlan> {
        GeneratorPlan::ALL.into_iter().find(|plan| plan.name() == name)
    }

    pub fn generation_enabled(self) -> bool {
        self != GeneratorPlan::Disabled
    }

    pub fn chunk_generation(self) -> bool {
        matches!(self, GeneratorPlan::SurfaceThenChunks | GeneratorPlan::ChunksOnly)
    }

    pub fn surface_generation(self) -> bool {
        matches!(self, GeneratorPlan::SurfaceThenChunks | GeneratorPlan::SurfaceOnly)
    }
}

/// `SessionConfig`'s values, in the order it registers them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionConfig {
    pub generator_plan: GeneratorPlan,
    pub max_generation_request_distance: i32,
    pub generation_center_chunk_x: i32,
    pub generation_center_chunk_z: i32,
    pub generation_max_chunk_radius: i32,
    pub generation_request_rate_limit: i32,
    pub real_time_updates: bool,
    pub real_time_update_distance: i32,
    pub synchronize_on_load: bool,
    pub max_sync_on_load_distance: i32,
    pub sync_on_load_rate_limit: i32,
    pub player_bandwidth_limit: i32,
}

impl SessionConfig {
    fn write(&self, out: &mut Writer) {
        out.byte(self.generator_plan as i8)
            .int(self.max_generation_request_distance)
            .int(self.generation_center_chunk_x)
            .int(self.generation_center_chunk_z)
            .int(self.generation_max_chunk_radius)
            .int(self.generation_request_rate_limit)
            .boolean(self.real_time_updates)
            .int(self.real_time_update_distance)
            .boolean(self.synchronize_on_load)
            .int(self.max_sync_on_load_distance)
            .int(self.sync_on_load_rate_limit)
            .int(self.player_bandwidth_limit);
    }

    fn read(reader: &mut Reader) -> Result<SessionConfig, Malformed> {
        let plan = reader.byte()?;
        let out_of_bounds = || Malformed(format!("java.lang.ArrayIndexOutOfBoundsException: Index {plan} out of bounds for length {}", GeneratorPlan::ALL.len()));
        Ok(SessionConfig {
            generator_plan: *GeneratorPlan::ALL.get(usize::try_from(plan).map_err(|_| out_of_bounds())?).ok_or_else(out_of_bounds)?,
            max_generation_request_distance: reader.int()?,
            generation_center_chunk_x: reader.int()?,
            generation_center_chunk_z: reader.int()?,
            generation_max_chunk_radius: reader.int()?,
            generation_request_rate_limit: reader.int()?,
            real_time_updates: reader.boolean()?,
            real_time_update_distance: reader.int()?,
            synchronize_on_load: reader.boolean()?,
            max_sync_on_load_distance: reader.int()?,
            sync_on_load_rate_limit: reader.int()?,
            player_bandwidth_limit: reader.int()?,
        })
    }

    /// `getValue` with a constraining config: each value constrained by the other side's.
    pub fn constrained_by(&self, client: &SessionConfig) -> SessionConfig {
        SessionConfig {
            generator_plan: constrain_plan(client.generator_plan, self.generator_plan),
            max_generation_request_distance: client.max_generation_request_distance.min(self.max_generation_request_distance),
            generation_center_chunk_x: self.generation_center_chunk_x,
            generation_center_chunk_z: self.generation_center_chunk_z,
            generation_max_chunk_radius: self.generation_max_chunk_radius,
            generation_request_rate_limit: client.generation_request_rate_limit.min(self.generation_request_rate_limit),
            real_time_updates: client.real_time_updates && self.real_time_updates,
            real_time_update_distance: client.real_time_update_distance.min(self.real_time_update_distance),
            synchronize_on_load: client.synchronize_on_load && self.synchronize_on_load,
            max_sync_on_load_distance: client.max_sync_on_load_distance.min(self.max_sync_on_load_distance),
            sync_on_load_rate_limit: client.sync_on_load_rate_limit.min(self.sync_on_load_rate_limit),
            player_bandwidth_limit: constrain_bandwidth(client.player_bandwidth_limit, self.player_bandwidth_limit),
        }
    }
}

/// The generator plan's constrainer: disabled on either side disables it, else the plan with the features both allow.
fn constrain_plan(client: GeneratorPlan, server: GeneratorPlan) -> GeneratorPlan {
    if client == GeneratorPlan::Disabled || server == GeneratorPlan::Disabled {
        return GeneratorPlan::Disabled;
    }
    let surface = client.surface_generation() && server.surface_generation();
    let chunks = client.chunk_generation() && server.chunk_generation();
    GeneratorPlan::ALL
        .into_iter()
        .find(|plan| plan.generation_enabled() && plan.surface_generation() == surface && plan.chunk_generation() == chunks)
        .unwrap_or(server)
}

/// The bandwidth limit's constrainer: 0 is no limit.
fn constrain_bandwidth(client: i32, server: i32) -> i32 {
    if client == 0 && server == 0 {
        return 0;
    }
    let limit = |value: i32| if value > 0 { value } else { i32::MAX };
    limit(client).min(limit(server))
}

/// `BeaconBeamDTO`: a block position and an ARGB colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BeaconBeam {
    pub pos: [i32; 3],
    pub color: i32,
}

/// `FullDataPayload`: the id of a buffer sent ahead in splits, and the section's beacon beams.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Payload {
    pub buffer_id: i32,
    pub beacon_beams: Vec<BeaconBeam>,
}

impl Payload {
    fn write(&self, out: &mut Writer) {
        out.int(self.buffer_id).int(self.beacon_beams.len() as i32);
        for beam in &self.beacon_beams {
            out.int(beam.pos[0]).int(beam.pos[1]).int(beam.pos[2]).int(beam.color);
        }
    }

    fn read(reader: &mut Reader) -> Result<Payload, Malformed> {
        let buffer_id = reader.int()?;
        let beacon_beams = reader.collection(|reader| Ok(BeaconBeam { pos: [reader.int()?, reader.int()?, reader.int()?], color: reader.int()? }))?;
        Ok(Payload { buffer_id, beacon_beams })
    }
}

/// `ExceptionMessage.EXCEPTION_LIST`, by index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    RateLimited,
    OutOfRange,
    Rejected,
    RequiresSplitting,
}

/// The messages, in `MessageRegistry`'s order: their ids count from 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    CloseReason { reason: String },
    LevelInit { dimension: String, server_key: String, level_key: String, server_time: i64 },
    RequestLevelInit { dimension: String },
    SessionConfig(SessionConfig),
    Cancel { request: i32 },
    Exception { request: i32, refusal: Refusal, message: String },
    FullDataSourceRequest { request: i32, level: String, section: i64, client_timestamp: Option<i64> },
    FullDataSourceResponse { request: i32, payload: Option<Payload> },
    FullDataPartialUpdate { level: String, payload: Payload },
    FullDataSplit { buffer_id: i32, bytes: Vec<u8>, first: bool },
}

/// What came on the channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decoded {
    Message(Message),
    /// `IncompatibleMessageInternalEvent`: another protocol version.
    Incompatible(i16),
    /// `ProtocolErrorInternalEvent`, with the exception `decodeMessage` caught.
    Error(String),
}

impl Message {
    fn id(&self) -> u16 {
        match self {
            Message::CloseReason { .. } => 1,
            Message::LevelInit { .. } => 2,
            Message::RequestLevelInit { .. } => 3,
            Message::SessionConfig(_) => 4,
            Message::Cancel { .. } => 5,
            Message::Exception { .. } => 6,
            Message::FullDataSourceRequest { .. } => 7,
            Message::FullDataSourceResponse { .. } => 8,
            Message::FullDataPartialUpdate { .. } => 9,
            Message::FullDataSplit { .. } => 10,
        }
    }

    /// `encodeMessage`: the protocol version, the id, the message.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Writer::new();
        out.short(PROTOCOL_VERSION).unsigned_short(self.id());
        match self {
            Message::CloseReason { reason } => {
                out.string(reason);
            }
            Message::LevelInit { dimension, server_key, level_key, server_time } => {
                out.string(dimension).string(server_key).string(level_key).long(*server_time);
            }
            Message::RequestLevelInit { dimension } => {
                out.string(dimension);
            }
            Message::SessionConfig(config) => config.write(&mut out),
            Message::Cancel { request } => {
                out.int(*request);
            }
            Message::Exception { request, refusal, message } => {
                out.int(*request).int(*refusal as i32).string(message);
            }
            Message::FullDataSourceRequest { request, level, section, client_timestamp } => {
                out.int(*request).string(level).long(*section).boolean(client_timestamp.is_some());
                if let Some(timestamp) = client_timestamp {
                    out.long(*timestamp);
                }
            }
            Message::FullDataSourceResponse { request, payload } => {
                out.int(*request).boolean(payload.is_some());
                if let Some(payload) = payload {
                    payload.write(&mut out);
                }
            }
            Message::FullDataPartialUpdate { level, payload } => {
                out.string(level);
                payload.write(&mut out);
            }
            Message::FullDataSplit { buffer_id, bytes, first } => {
                out.int(*buffer_id).int(bytes.len() as i32).raw(bytes).boolean(*first);
            }
        }
        out.finish()
    }

    /// `decodeMessage`.
    pub fn decode(data: &[u8]) -> Decoded {
        let mut reader = Reader::new(data);
        let version = match reader.short() {
            Ok(version) => version,
            Err(Malformed(exception)) => return Decoded::Error(exception),
        };
        if version != PROTOCOL_VERSION {
            return Decoded::Incompatible(version);
        }
        match Message::fields(&mut reader) {
            Ok(_) if reader.remaining() > 0 => Decoded::Error("java.io.IOException: Buffer has not been fully read".to_owned()),
            Ok(message) => Decoded::Message(message),
            Err(Malformed(exception)) => Decoded::Error(exception),
        }
    }

    fn fields(reader: &mut Reader) -> Result<Message, Malformed> {
        let id = reader.unsigned_short()?;
        // Trackable messages wrap what their fields throw (`AbstractTrackableMessage.decode`).
        let wrapped = |result: Result<Message, Malformed>| result.map_err(|Malformed(exception)| Malformed(format!("java.lang.RuntimeException: {exception}")));
        match id {
            5..=8 => wrapped(Message::trackable(id, reader)),
            _ => Message::plain(id, reader),
        }
    }

    fn trackable(id: u16, reader: &mut Reader) -> Result<Message, Malformed> {
        Ok(match id {
            5 => Message::Cancel { request: reader.int()? },
            6 => {
                let request = reader.int()?;
                let index = reader.int()?;
                let refusal = match index {
                    0 => Refusal::RateLimited,
                    1 => Refusal::OutOfRange,
                    2 => Refusal::Rejected,
                    3 => Refusal::RequiresSplitting,
                    _ => return Err(Malformed(format!("java.lang.IndexOutOfBoundsException: Index {index} out of bounds for length 4"))),
                };
                Message::Exception { request, refusal, message: reader.string()? }
            }
            7 => Message::FullDataSourceRequest { request: reader.int()?, level: reader.string()?, section: reader.long()?, client_timestamp: reader.optional(Reader::long)? },
            _ => Message::FullDataSourceResponse { request: reader.int()?, payload: reader.optional(Payload::read)? },
        })
    }

    fn plain(id: u16, reader: &mut Reader) -> Result<Message, Malformed> {
        Ok(match id {
            1 => Message::CloseReason { reason: reader.string()? },
            2 => Message::LevelInit { dimension: reader.string()?, server_key: reader.string()?, level_key: reader.string()?, server_time: reader.long()? },
            3 => Message::RequestLevelInit { dimension: reader.string()? },
            4 => Message::SessionConfig(SessionConfig::read(reader)?),
            9 => Message::FullDataPartialUpdate { level: reader.string()?, payload: Payload::read(reader)? },
            10 => {
                let buffer_id = reader.int()?;
                let length = reader.int()?;
                let length = usize::try_from(length).map_err(|_| Malformed(format!("java.lang.IllegalArgumentException: length: {length} (expected: >= 0)")))?;
                let bytes = reader.take(length)?.to_vec();
                Message::FullDataSplit { buffer_id, bytes, first: reader.boolean()? }
            }
            _ => return Err(Malformed(format!("java.lang.IllegalArgumentException: Invalid message ID: {id}"))),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_round_trip() {
        let messages = [
            Message::CloseReason { reason: "Incompatible protocol version".to_owned() },
            Message::LevelInit { dimension: "minecraft:overworld".to_owned(), server_key: String::new(), level_key: "abc@minecraft:overworld".to_owned(), server_time: 5 },
            Message::Exception { request: 7, refusal: Refusal::OutOfRange, message: "Section out of allowed bounds".to_owned() },
            Message::FullDataSourceRequest { request: 1, level: "minecraft:overworld".to_owned(), section: 42, client_timestamp: Some(9) },
            Message::FullDataSourceResponse { request: 1, payload: Some(Payload { buffer_id: 3, beacon_beams: vec![BeaconBeam { pos: [1, 2, 3], color: -1 }] }) },
            Message::FullDataSplit { buffer_id: 3, bytes: vec![1, 2, 3], first: true },
        ];
        for message in messages {
            assert_eq!(Message::decode(&message.encode()), Decoded::Message(message));
        }
        assert_eq!(Message::decode(&[0, 16, 0, 1]), Decoded::Incompatible(16));
        assert_eq!(Message::decode(&[0, 17, 0, 99]), Decoded::Error("java.lang.IllegalArgumentException: Invalid message ID: 99".to_owned()));
        assert_eq!(Message::decode(&[0, 17, 0, 1, 0, 0, 7]), Decoded::Error("java.io.IOException: Buffer has not been fully read".to_owned()));
        assert_eq!(
            Message::decode(&[0, 17, 0, 5, 0]),
            Decoded::Error("java.lang.RuntimeException: java.lang.IndexOutOfBoundsException: readerIndex(26) + length(4) exceeds writerIndex(27): AdaptivePoolingAllocator$AdaptiveByteBuf(ridx: 26, widx: 27, cap: 27)".to_owned())
        );
    }

    #[test]
    fn plans_constrain_like_dh() {
        assert_eq!(constrain_plan(GeneratorPlan::SurfaceOnly, GeneratorPlan::ChunksOnly), GeneratorPlan::ChunksOnly);
        assert_eq!(constrain_plan(GeneratorPlan::SurfaceThenChunks, GeneratorPlan::SurfaceOnly), GeneratorPlan::SurfaceOnly);
        assert_eq!(constrain_plan(GeneratorPlan::Disabled, GeneratorPlan::SurfaceOnly), GeneratorPlan::Disabled);
        assert_eq!(constrain_bandwidth(0, 500), 500);
        assert_eq!(constrain_bandwidth(0, 0), 0);
    }
}
