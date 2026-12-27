use calcite_nbt::{Compound, Tag};
use calcite_random::RandomSource;

use super::super::combat::uuid_of;
use crate::game::entities::data::SynchedData;
use crate::game::entities::wire_values::{long_of, long_value};

pub const NO_ANGER_END_TIME: i64 = -1;
const ANGER_END_TIME: &str = "anger_end_time";
const ANGRY_AT: &str = "angry_at";
const ANGER_TIME: &str = "AngerTime";
const MIN_ANGER_TICKS: i32 = 400;
const MAX_ANGER_TICKS: i32 = 780;

#[derive(Default)]
pub struct Anger {
    pub target: Option<u128>,
    pub end: i64,
    pub unsettled: Option<Unsettled>,
    /// Whether the mob stays angry until something calms it.
    pub endless: bool,
}

pub struct Unsettled {
    pub anger_time: Option<i64>,
}

pub fn end_time(data: &SynchedData, slot: u8) -> i64 {
    long_of(data.get(slot))
}

pub fn set_end_time(data: &mut SynchedData, slot: u8, end: i64) {
    data.set(slot, long_value(end));
}

pub fn is_angry(end: i64, game_time: i64) -> bool {
    end > 0 && end - game_time > 0
}

pub fn anger_ticks(random: &mut impl RandomSource) -> i64 {
    i64::from(random.next_int_between_inclusive(MIN_ANGER_TICKS, MAX_ANGER_TICKS))
}

impl Anger {
    pub fn save(&self, data: &SynchedData, slot: u8, put: &mut impl FnMut(&str, Tag)) {
        match self.unsettled_time() {
            Some(anger_time) => put(ANGER_TIME, Tag::Int(anger_time)),
            None => put(ANGER_END_TIME, Tag::Long(end_time(data, slot))),
        }
        if let Some(target) = self.target {
            put(ANGRY_AT, Tag::from_uuid(target));
        }
    }

    /// The old `AngerTime` an entity loaded with, before it joins a level. Java turns it into an end time from the
    /// level's clock as it loads; here that waits for the level, so a save in between, such as a structure's mob being
    /// finalized, keeps the time left.
    fn unsettled_time(&self) -> Option<i32> {
        self.unsettled.as_ref().and_then(|unsettled| unsettled.anger_time).map(|time| time as i32)
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData, slot: u8) {
        set_end_time(data, slot, tag.long(ANGER_END_TIME).unwrap_or(NO_ANGER_END_TIME));
        self.read_unsettled(tag);
    }

    pub fn save_kept(&self, put: &mut impl FnMut(&str, Tag)) {
        match self.unsettled_time() {
            Some(anger_time) => put(ANGER_TIME, Tag::Int(anger_time)),
            None => put(ANGER_END_TIME, Tag::Long(self.end)),
        }
        if let Some(target) = self.target {
            put(ANGRY_AT, Tag::from_uuid(target));
        }
    }

    pub fn load_kept(&mut self, tag: &Compound) {
        self.end = tag.long(ANGER_END_TIME).unwrap_or(NO_ANGER_END_TIME);
        self.read_unsettled(tag);
    }

    fn read_unsettled(&mut self, tag: &Compound) {
        let anger_time = if tag.long(ANGER_END_TIME).is_some() { None } else { tag.int(ANGER_TIME).map(i64::from) };
        self.unsettled = Some(Unsettled { anger_time });
        self.target = uuid_of(tag.get(ANGRY_AT));
    }
}
