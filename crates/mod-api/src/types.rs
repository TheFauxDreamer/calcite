use std::fmt;

use serde::{Deserialize, Serialize};

/// A player's UUID. It stays the same across sessions and name changes, so it is the key to store per-player data under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PlayerId(pub u128);

impl PlayerId {
    /// Parses the hyphenated form, such as `069a79f4-44e9-4726-a5be-fca90e38aaf5`, or the same 32 digits without hyphens.
    pub fn parse(text: &str) -> Option<PlayerId> {
        let digits: String = text.chars().filter(|&c| c != '-').collect();
        if digits.len() != 32 {
            return None;
        }
        u128::from_str_radix(&digits, 16).ok().map(PlayerId)
    }
}

impl fmt::Display for PlayerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let hex = format!("{:032x}", self.0);
        write!(f, "{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
    }
}

impl Serialize for PlayerId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for PlayerId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<PlayerId, D::Error> {
        let text = String::deserialize(deserializer)?;
        PlayerId::parse(&text).ok_or_else(|| serde::de::Error::custom(format!("not a UUID: {text}")))
    }
}

/// A dimension, by its identifier, such as `minecraft:overworld`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LevelId(pub String);

impl LevelId {
    pub const OVERWORLD: &'static str = "minecraft:overworld";
    pub const NETHER: &'static str = "minecraft:the_nether";
    pub const END: &'static str = "minecraft:the_end";

    pub fn new(name: impl Into<String>) -> LevelId {
        LevelId(name.into())
    }

    pub fn overworld() -> LevelId {
        LevelId::new(LevelId::OVERWORLD)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for LevelId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The position of a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct BlockPos {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl BlockPos {
    pub const fn new(x: i32, y: i32, z: i32) -> BlockPos {
        BlockPos { x, y, z }
    }

    /// The block that contains a point, as vanilla's `BlockPos.containing` gives it.
    pub fn containing([x, y, z]: [f64; 3]) -> BlockPos {
        BlockPos::new(x.floor() as i32, y.floor() as i32, z.floor() as i32)
    }

    pub fn offset(self, direction: Direction) -> BlockPos {
        let [dx, dy, dz] = direction.step();
        BlockPos::new(self.x + dx, self.y + dy, self.z + dz)
    }

    /// The chunk this block is in, as `(x, z)`.
    pub fn chunk(self) -> (i32, i32) {
        (self.x >> 4, self.z >> 4)
    }

    pub fn center(self) -> [f64; 3] {
        [f64::from(self.x) + 0.5, f64::from(self.y), f64::from(self.z) + 0.5]
    }
}

impl fmt::Display for BlockPos {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {} {}", self.x, self.y, self.z)
    }
}

/// A face of a block, in vanilla's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

impl Direction {
    pub const ALL: [Direction; 6] = [Direction::Down, Direction::Up, Direction::North, Direction::South, Direction::West, Direction::East];

    pub fn step(self) -> [i32; 3] {
        match self {
            Direction::Down => [0, -1, 0],
            Direction::Up => [0, 1, 0],
            Direction::North => [0, 0, -1],
            Direction::South => [0, 0, 1],
            Direction::West => [-1, 0, 0],
            Direction::East => [1, 0, 0],
        }
    }
}

/// Which hand a player used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Hand {
    Main,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GameMode {
    Survival,
    Creative,
    Adventure,
    Spectator,
}

impl GameMode {
    pub fn from_id(id: u8) -> GameMode {
        match id {
            1 => GameMode::Creative,
            2 => GameMode::Adventure,
            3 => GameMode::Spectator,
            _ => GameMode::Survival,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            GameMode::Survival => "survival",
            GameMode::Creative => "creative",
            GameMode::Adventure => "adventure",
            GameMode::Spectator => "spectator",
        }
    }
}

/// What the server knows about a player who is in the game.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerInfo {
    pub id: PlayerId,
    pub name: String,
    pub level: LevelId,
    pub position: [f64; 3],
    /// Yaw then pitch, in degrees.
    pub rotation: [f32; 2],
    pub game_mode: GameMode,
    /// The operator level from `ops.json`, 0 to 4.
    pub op_level: u8,
    /// How far above `position` the eyes are in the player's pose: `getEyePosition` is `position` plus this.
    pub eye_height: f64,
    /// The player the camera follows when spectating one (`getCamera`), if not the player themself.
    pub camera: Option<PlayerId>,
}

impl PlayerInfo {
    pub fn block_pos(&self) -> BlockPos {
        BlockPos::containing(self.position)
    }

    /// `getEyePosition`.
    pub fn eye_position(&self) -> [f64; 3] {
        let [x, y, z] = self.position;
        [x, y + self.eye_height, z]
    }
}

/// An item to give, as the `/give` command takes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemSpec {
    /// The item's identifier, such as `minecraft:diamond`.
    pub id: String,
    pub count: u32,
    /// Data components in command syntax, without the brackets, such as `custom_name="Spade",unbreakable={}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub components: Option<String>,
}

impl ItemSpec {
    pub fn new(id: impl Into<String>, count: u32) -> ItemSpec {
        ItemSpec { id: id.into(), count, components: None }
    }

    pub fn with_components(mut self, components: impl Into<String>) -> ItemSpec {
        self.components = Some(components.into());
        self
    }

    /// The item as `/give` takes it: `minecraft:diamond[components]`.
    pub fn command_text(&self) -> String {
        match &self.components {
            Some(components) => format!("{}[{components}]", self.id),
            None => self.id.clone(),
        }
    }
}

/// How long a title stays, in ticks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TitleTimes {
    pub fade_in: i32,
    pub stay: i32,
    pub fade_out: i32,
}

impl Default for TitleTimes {
    fn default() -> TitleTimes {
        TitleTimes { fade_in: 10, stay: 70, fade_out: 20 }
    }
}

/// Fabric's `ActionResult`, the answer to the `Use…Callback` and `Attack…Callback` events.
///
/// `Pass` lets the next listener decide and, when none decides, lets vanilla handle the action. Any other answer stops
/// the listeners after it. `Fail` cancels the action; the server then puts the client back in step with the world.
/// `Success` and `Consume` also stop vanilla's handling, as in Fabric, but this server treats them like `Fail` for now:
/// the action does not happen and the mod is expected to have done what it wanted instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActionResult {
    Pass,
    Success,
    Consume,
    Fail,
}

impl ActionResult {
    pub fn is_pass(self) -> bool {
        self == ActionResult::Pass
    }
}

/// A level's world border, as `WorldBorder` reports it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorldBorder {
    /// The center's x and z.
    pub center: [f64; 2],
    /// The side, in blocks.
    pub size: f64,
}

/// Where players respawn by default (`LevelData.RespawnData`).
#[derive(Debug, Clone, PartialEq)]
pub struct Spawn {
    pub level: LevelId,
    pub pos: BlockPos,
    pub yaw: f32,
    pub pitch: f32,
}

/// `BossEvent.BossBarColor`, in vanilla's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BossBarColor {
    Pink,
    Blue,
    Red,
    Green,
    Yellow,
    Purple,
    White,
}

/// A boss bar a mod shows, as a Fabric mod's own `ServerBossEvent`: never saved, gone with the server. The overlay is
/// always `PROGRESS`.
#[derive(Debug, Clone, PartialEq)]
pub struct BossBar {
    pub name: crate::Text,
    pub progress: f32,
    pub color: BossBarColor,
    pub visible: bool,
    pub darken_screen: bool,
    pub play_music: bool,
    pub create_fog: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Warn,
    Error,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_ids_print_and_parse_like_java_uuids() {
        let id = PlayerId(0x069a79f4_44e9_4726_a5be_fca90e38aaf5);
        assert_eq!(id.to_string(), "069a79f4-44e9-4726-a5be-fca90e38aaf5");
        assert_eq!(PlayerId::parse("069a79f4-44e9-4726-a5be-fca90e38aaf5"), Some(id));
        assert_eq!(PlayerId::parse("069a79f444e94726a5befca90e38aaf5"), Some(id));
        assert_eq!(PlayerId::parse("not-a-uuid"), None);
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, "\"069a79f4-44e9-4726-a5be-fca90e38aaf5\"");
        assert_eq!(serde_json::from_str::<PlayerId>(&json).unwrap(), id);
    }

    #[test]
    fn block_pos_contains_negative_points() {
        assert_eq!(BlockPos::containing([-0.5, 64.0, 15.99]), BlockPos::new(-1, 64, 15));
        assert_eq!(BlockPos::new(-1, 0, 17).chunk(), (-1, 1));
    }

    #[test]
    fn items_print_as_give_takes_them() {
        assert_eq!(ItemSpec::new("minecraft:stone", 3).command_text(), "minecraft:stone");
        assert_eq!(ItemSpec::new("minecraft:stick", 1).with_components("unbreakable={}").command_text(), "minecraft:stick[unbreakable={}]");
    }
}
