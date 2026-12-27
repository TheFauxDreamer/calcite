//! `AetherTimeAttachment`: whether the Aether has its eternal day, a Fabric data attachment saved with the dimension.

use std::path::Path;

use calcite_nbt::{Compound, Tag};
use calcite_protocol::PacketWriter;
use calcite_data::packets::play::clientbound;
use calcite_world::{SavedFile, read_saved_file, write_named_saved_data};

use super::config::config;

pub const CLOCK: &str = "aether:aether";
const NAMESPACE: &str = "fabric";
const FILE: &str = "attachments";
const ATTACHMENTS: &str = "fabric:attachments";
const TIME: &str = "aether:aether_time";
const CHANNEL: &str = "aether:sync_aether_time_attachment";
const TYPE_BOOLEAN: i32 = 3;

pub struct AetherTime {
    pub started: bool,
    pub eternal_day: bool,
    pub should_wait: bool,
    others: Compound,
    saved: Option<(bool, bool, bool)>,
}

impl AetherTime {
    pub fn load(folder: &Path) -> AetherTime {
        let mut time = AetherTime { started: false, eternal_day: true, should_wait: false, others: Compound::new(), saved: None };
        let SavedFile::Read(Some(Tag::Compound(mut data))) = read_saved_file(folder, NAMESPACE, FILE) else {
            return time;
        };
        let Some(Tag::Compound(mut attachments)) = data.remove(ATTACHMENTS) else {
            return time;
        };
        if let Some(Tag::Compound(saved)) = attachments.remove(TIME)
            && let (Some(eternal_day), Some(should_wait)) = (saved.boolean("eternal_day"), saved.boolean("should_wait"))
        {
            let started = saved.boolean("started").unwrap_or(false) || saved.get("day_time").is_some_and(|time| *time != Tag::Long(-1));
            time = AetherTime { started, eternal_day, should_wait, others: Compound::new(), saved: Some((started, eternal_day, should_wait)) };
        }
        time.others = attachments;
        time
    }

    pub fn save_if_dirty(&mut self, folder: &Path) -> std::io::Result<()> {
        let now = (self.started, self.eternal_day, self.should_wait);
        if self.saved == Some(now) {
            return Ok(());
        }
        let mut time = Compound::new();
        if self.started {
            time.insert("started".to_owned(), Tag::Byte(1));
        }
        time.insert("eternal_day".to_owned(), Tag::Byte(i8::from(self.eternal_day)));
        time.insert("should_wait".to_owned(), Tag::Byte(i8::from(self.should_wait)));
        let mut attachments = self.others.clone();
        attachments.insert(TIME.to_owned(), Tag::Compound(time));
        let mut data = Compound::new();
        data.insert(ATTACHMENTS.to_owned(), Tag::Compound(attachments));
        write_named_saved_data(folder, NAMESPACE, FILE, data)?;
        self.saved = Some(now);
        Ok(())
    }

    /// `AetherTimeSyncPacket`.
    pub fn sync_packet(key: &str, value: bool) -> Vec<u8> {
        let mut packet = PacketWriter::new(clientbound::CUSTOM_PAYLOAD);
        packet.utf(CHANNEL, 32767).expect("channel names are short").utf(key, 32767).expect("keys are short");
        packet.i32(TYPE_BOOLEAN).bool(true).bool(value).finish()
    }

    /// Whether the Aether follows the Overworld's clock (`isTimeSynced`).
    pub fn synced(&self) -> bool {
        config().sync_aether_time && !self.eternal_day && !self.should_wait
    }
}

/// `AetherTimeAttachment.configMultiplier`: how many times longer an Aether day is.
pub fn day_length_multiplier() -> i64 {
    if config().normal_length_aether_time || config().sync_aether_time { 1 } else { 3 }
}

/// `DimensionHooks.teleportationTimer`: how much longer a player who fell out of the Aether may be in the air. All
/// players share it, as in the mod.
static FALL_TICKS: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

pub fn set_fall_ticks(ticks: i32) {
    FALL_TICKS.store(ticks, std::sync::atomic::Ordering::Relaxed);
}

/// Counts down, or ends the time early for a player who landed. Whether there was time left.
pub fn fall_ticks_left(landed: bool) -> bool {
    let left = FALL_TICKS.load(std::sync::atomic::Ordering::Relaxed);
    let next = if left > 0 { left - 1 } else { left };
    set_fall_ticks(if next < 0 || landed { 0 } else { next });
    left > 0
}
