use std::fs;
use std::path::{Path, PathBuf};

use calcite_parity::{Helper, scratch_dir};

use super::MANIFEST_DIR;
use super::chunks::ROVER;
use super::players::offline_uuid;
use super::combat::{MEDIC, VICTIM};
use super::containers::PEEKER;
use super::enchanting_table::{ENCHANTER, SCHOLAR};
use super::digging::{CREATOR, MINER, ONLOOKER};
use super::designing::{ARCHITECT, WITNESS};
use super::harvesting::{GARDENER, HARVESTER};
use super::placing::{BUILDER, BYSTANDER};
use super::reach::{HELPER, RANGER, VISITOR};
use super::landing::FALLER;
use super::climbing::CLIMBER;
use super::gliding::GLIDER;
use super::swimming::SWIMMER;
use super::igniting::{KINDLER, STOKER};
use super::signs::SCRIBE;
use super::transforming::{FARMER, NEIGHBOR};
use super::respawn::{HOARDER, PHOENIX};
use super::aether_bosses::BACKER;
use super::sight::{STRIDER, WATCHER};
use super::stance::HOLDER;
use super::consuming::GLUTTON;
use super::using::{DINER, EATER};
use super::parrots::PERCHER;

pub const RETURNING: &str = "Returning";
const WRITER: &str = "tests/network_parity/WritePlayer.java";
const SOURCE_SUFFIX: &str = "_player.snbt";
const PLAYER_DATA: &str = "players/data";
pub const NAMES: [&str; 38] = [
    RETURNING, HOLDER, WATCHER, STRIDER, ROVER, MEDIC, VICTIM, PHOENIX, HOARDER, FALLER, SWIMMER, CLIMBER, GLIDER, PERCHER, MINER, CREATOR, ONLOOKER, BUILDER, ARCHITECT,
    BYSTANDER, VISITOR, RANGER, WITNESS, HELPER, PEEKER, HARVESTER, GARDENER, ENCHANTER, SCHOLAR, EATER, DINER, GLUTTON, FARMER, NEIGHBOR, STOKER, KINDLER, SCRIBE, BACKER,
];

pub struct SavedPlayer {
    pub name: &'static str,
    file: Vec<u8>,
}

pub fn writer() -> PathBuf {
    Path::new(MANIFEST_DIR).join(WRITER)
}

pub fn source(name: &str) -> PathBuf {
    writer().with_file_name(format!("{}{SOURCE_SUFFIX}", name.to_lowercase()))
}

pub fn saved_players() -> Vec<SavedPlayer> {
    NAMES
        .into_iter()
        .map(|name| {
            let snbt = fs::read_to_string(source(name)).unwrap_or_else(|error| panic!("the saved player {name} can't be read: {error}"));
            SavedPlayer { name, file: player_file(name, &snbt) }
        })
        .collect()
}

fn player_file(name: &str, snbt: &str) -> Vec<u8> {
    let path = scratch_dir(&format!("saved-player-{name}")).join("player.dat");
    Helper {
        manifest_dir: MANIFEST_DIR,
        source: WRITER,
        args: &[path.to_str().expect("temp paths are text")],
        input: snbt.as_bytes(),
        reads: &[],
        writes: &[&path],
    }
    .run();
    fs::read(&path).expect("the writer saved the player file")
}

pub fn place(world: &Path, players: &[&SavedPlayer]) {
    let dir = world.join(PLAYER_DATA);
    fs::create_dir_all(&dir).expect("writable");
    for player in players {
        let path = dir.join(format!("{}.dat", offline_uuid(player.name)));
        fs::write(path, &player.file).expect("writable");
    }
}

pub fn unplaced(world: &Path, placed: &[&str]) -> Vec<String> {
    NAMES
        .into_iter()
        .filter(|name| !placed.contains(name) && world.join(PLAYER_DATA).join(format!("{}.dat", offline_uuid(name))).is_file())
        .map(|name| format!("saved player {name} joined without its saved file, because the group names it in a way tape_key::saved_players doesn't see"))
        .collect()
}
