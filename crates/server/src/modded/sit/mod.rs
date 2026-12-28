//! Sit 1.5.3: a right-click with an empty main hand on the top of a bottom slab, upright stairs or half a bed sits the
//! player on it. The seat is an invisible entity, in `game/entities/sit.rs`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

use calcite_data::{BedRule, BlockState, Direction, ReplaceRule, entity_type_id};
use toml::Table;

use super::synced_config::{Default as Initial, Entry, complete, number, payload, read};
use crate::world::Level;
use crate::world::beds::{bed_kind, neighbour_direction};
use crate::world::blocks::Pos;
use crate::world::interaction::value;

pub const SEAT: &str = "sit:entity_sit";
const FILE: &str = "config/sit-synced.toml";
const FILE_NAME: &str = "sit-synced.toml";
const REACH: &str = "block_reach_distance";
const SETTINGS: &[Entry] = &[Entry {
    section: "",
    comment: "The maximum distance in blocks that the player can be away from a block to still be able to sit on it.\nDo note, that this is limited by how far a player can access a block in vanilla Minecraft.\nIf this is set to 0, the player has to stand on top of the block to be able to sit on it.\n Default: 4\n Range: 0 ~ 1000",
    key: REACH,
    default: Initial::Within(4, [0, 1000]),
}];

static LOADED: OnceLock<Table> = OnceLock::new();

pub fn present() -> bool {
    static PRESENT: OnceLock<bool> = OnceLock::new();
    *PRESENT.get_or_init(|| entity_type_id(SEAT).is_some())
}

pub fn load(directory: &Path) {
    let _ = LOADED.set(read(&directory.join(FILE), SETTINGS));
}

fn settings() -> &'static Table {
    LOADED.get_or_init(|| complete(SETTINGS, &Table::new()).0)
}

fn reach() -> i32 {
    settings().get(REACH).and_then(number).map_or(0, |reach| reach as i32)
}

/// `ConfigFilePayload` of the settings, as their file has them.
pub fn synced() -> Vec<u8> {
    payload(FILE, FILE_NAME, SETTINGS, settings())
}

/// `SitUtil.OCCUPIED`: the seats taken, by dimension and block. Not saved.
#[derive(Default)]
pub struct Seats {
    taken: HashMap<(usize, Pos), Seat>,
}

struct Seat {
    entity: i32,
    /// Where its player was before sitting down.
    before: [f64; 3],
}

impl Seats {
    pub fn take(&mut self, level: usize, pos: Pos, entity: i32, before: [f64; 3]) {
        self.taken.insert((level, pos), Seat { entity, before });
    }

    /// Frees the block, whichever seat it has. Gives the seat it had.
    pub fn free(&mut self, level: usize, pos: Pos) -> Option<i32> {
        self.taken.remove(&(level, pos)).map(|seat| seat.entity)
    }

    pub fn occupied(&self, level: usize, pos: Pos) -> bool {
        self.taken.contains_key(&(level, pos))
    }

    /// Whether an entity is one of the seats taken, in any dimension.
    pub fn holds(&self, entity: i32) -> bool {
        self.taken.values().any(|seat| seat.entity == entity)
    }

    pub fn before(&self, level: usize, entity: i32) -> Option<[f64; 3]> {
        self.taken.iter().find(|((dimension, _), seat)| *dimension == level && seat.entity == entity).map(|(_, seat)| seat.before)
    }
}

/// `SitHandler.isPlayerInRange`.
pub fn in_range(player: Pos, block: Pos) -> bool {
    within(player, block, reach())
}

fn within(player: Pos, block: Pos, reach: i32) -> bool {
    if reach == 0 {
        return player[0] == block[0] && player[2] == block[2] && player[1] - block[1] <= 1;
    }
    (0..3).all(|axis| (player[axis] - block[axis]).abs() <= reach)
}

fn is_bed(state: BlockState) -> bool {
    bed_kind(state) == Some(BedRule::Bed)
}

/// What `SitHandler` asks of the blocks: a bottom slab, upright stairs or a bed without its other half, and air above.
pub fn offers_seat(level: &Level, pos: Pos) -> bool {
    let state = level.block(pos);
    let sits = if state.block().replace_rule() == ReplaceRule::Slab {
        value(state, "type") == Some("bottom")
    } else if state.is_stairs() {
        value(state, "half") == Some("bottom")
    } else {
        is_bed(state) && !is_bed(level.block(neighbour_direction(state).relative(pos)))
    };
    sits && level.block(Direction::Up.relative(pos)).is_air()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modded::synced_config::{arranged, commented, written};

    #[test]
    fn a_player_sits_within_reach() {
        let block = [10, 64, -3];
        assert!(within([14, 60, -7], block, 4));
        assert!(!within([15, 64, -3], block, 4));
        assert!(!within([10, 69, -3], block, 4));
        assert!(!within([10, 64, -8], block, 4));
    }

    #[test]
    fn without_reach_a_player_stands_on_the_block() {
        let block = [10, 64, -3];
        assert!(within([10, 64, -3], block, 0));
        assert!(within([10, 65, -3], block, 0));
        assert!(!within([10, 66, -3], block, 0));
        assert!(!within([11, 65, -3], block, 0));
        assert!(!within([10, 65, -4], block, 0));
    }

    #[test]
    fn the_settings_file_reads_as_on_fabric() {
        let text = written(&arranged(SETTINGS, ""), &complete(SETTINGS, &Table::new()).0);
        assert!(text.starts_with("#The maximum distance in blocks"));
        assert!(text.ends_with("able to sit on it.\n# Default: 4\n# Range: 0 ~ 1000\nblock_reach_distance = 4\n"));
    }

    #[test]
    fn a_wrong_reach_is_corrected() {
        let corrected = |text: &str| {
            let (table, whole) = complete(SETTINGS, &text.parse().unwrap());
            (table[REACH].as_integer().unwrap(), whole)
        };
        assert_eq!(corrected("block_reach_distance = 7"), (7, true));
        assert_eq!(corrected("block_reach_distance = 2000"), (1000, false));
        assert_eq!(corrected("block_reach_distance = -1"), (0, false));
        assert_eq!(corrected("block_reach_distance = \"far\""), (4, false));
        assert_eq!(corrected(""), (4, false));
        assert_eq!(corrected("block_reach_distance = 1000.5"), (1000, false));
        assert_eq!(corrected("block_reach_distance = 7\nother = 1"), (7, false));
        assert_eq!(corrected("block_reach_distance = 7\n[more]"), (7, false));
        let (table, whole) = complete(SETTINGS, &"block_reach_distance = 3.9".parse().unwrap());
        assert_eq!((table[REACH].as_float(), whole), (Some(3.9), true));
    }

    #[test]
    fn a_file_with_other_comments_is_written_again() {
        let text = written(&arranged(SETTINGS, ""), &complete(SETTINGS, &Table::new()).0);
        assert!(commented(SETTINGS, &text));
        assert!(commented(SETTINGS, &text.replace('\n', "\r\n")));
        assert!(!commented(SETTINGS, "block_reach_distance = 4\n"));
        assert!(!commented(SETTINGS, &text.replace("= 4", "= 4 # near")));
        assert!(!commented(SETTINGS, &format!("# mine\n{text}")));
    }

    #[test]
    fn a_seat_is_known_by_its_block_and_its_entity() {
        let mut seats = Seats::default();
        seats.take(0, [1, 2, 3], 7, [1.5, 3.0, 3.5]);
        assert!(seats.occupied(0, [1, 2, 3]) && !seats.occupied(1, [1, 2, 3]));
        assert!(seats.holds(7) && !seats.holds(8));
        assert_eq!((seats.before(0, 7), seats.before(1, 7)), (Some([1.5, 3.0, 3.5]), None));
        assert_eq!((seats.free(0, [1, 2, 3]), seats.free(0, [1, 2, 3])), (Some(7), None));
    }
}
