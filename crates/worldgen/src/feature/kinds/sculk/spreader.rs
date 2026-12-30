use calcite_java::{BlockPosKey, OpenHashMap};

use super::cursor::Cursor;
use super::{SculkConfig, SculkLevel};

pub const MAX_CHARGE: i32 = 1000;
pub const MAX_CURSORS: usize = 32;
pub(super) const MAX_CURSOR_DISTANCE: i32 = 1024;
const CHARGE_EVENT: i32 = 3006;
const PARTICLE_SHIFT: i32 = 6;
const PARTICLE_DIVISOR: f32 = 2.3;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SculkSpreader {
    pub cursors: Vec<Cursor>,
}

impl SculkSpreader {
    pub fn add_cursors(&mut self, start: [i32; 3], mut charge: i32) {
        while charge > 0 {
            let current = charge.min(MAX_CHARGE);
            self.add_cursor(Cursor::new(start, current));
            charge -= current;
        }
    }

    pub fn add_cursor(&mut self, cursor: Cursor) {
        if self.cursors.len() < MAX_CURSORS {
            self.cursors.push(cursor);
        }
    }

    pub fn update_cursors<L: SculkLevel>(&mut self, level: &mut L, random: &mut L::Random, origin: [i32; 3], spread_veins: bool, config: &SculkConfig) {
        if self.cursors.is_empty() {
            return;
        }
        let shows_events = level.shows_events();
        let mut charges: OpenHashMap<BlockPosKey, i32> = OpenHashMap::default();
        let mut mergeable = Mergeable::default();
        let mut kept = 0;
        for index in 0..self.cursors.len() {
            let mut cursor = self.cursors[index];
            if cursor.is_unreasonable(origin) {
                continue;
            }
            cursor.update(level, random, origin, spread_veins, config);
            if cursor.charge <= 0 {
                level.level_event(CHARGE_EVENT, cursor.position, 0);
                continue;
            }
            if shows_events {
                *charges.get_or_insert_with(BlockPosKey(cursor.position), || 0) += cursor.charge;
            }
            if shows_events || !config.world_generation {
                match mergeable.find(cursor.position) {
                    Some(existing) if !config.world_generation && cursor.charge + self.cursors[existing].charge <= MAX_CHARGE => {
                        self.cursors[existing].merge_with(&mut cursor);
                        continue;
                    }
                    Some(existing) if cursor.charge >= self.cursors[existing].charge => {}
                    _ => mergeable.set(cursor.position, kept),
                }
            }
            self.cursors[kept] = cursor;
            kept += 1;
        }
        self.cursors.truncate(kept);
        for (&BlockPosKey(position), &charge) in charges.iter() {
            let faces = mergeable.find(position).and_then(|index| self.cursors[index].facings);
            if let Some(faces) = faces
                && charge > 0
            {
                let particles = (calcite_math::log1p(f64::from(charge)) / f64::from(PARTICLE_DIVISOR)) as i32 + 1;
                level.level_event(CHARGE_EVENT, position, (particles << PARTICLE_SHIFT) + i32::from(faces));
            }
        }
    }
}

#[derive(Default)]
struct Mergeable(Vec<([i32; 3], usize)>);

impl Mergeable {
    fn find(&self, position: [i32; 3]) -> Option<usize> {
        self.0.iter().find(|(known, _)| *known == position).map(|&(_, index)| index)
    }

    fn set(&mut self, position: [i32; 3], index: usize) {
        match self.0.iter_mut().find(|(known, _)| *known == position) {
            Some(known) => known.1 = index,
            None => self.0.push((position, index)),
        }
    }
}
