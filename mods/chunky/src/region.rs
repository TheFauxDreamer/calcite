//! Region files, read and trimmed directly as Chunky does (`org.popcraft.chunky.nbt.util.RegionFile`,
//! `RegionStatusReader`, `TrimRegion`, `TrimCommand`): the server may have them open, which is why a trim asks for a
//! restart.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use calcite_anvil::{Compression, RegionFile};
use calcite_mod_api::nbt::{self, Accounter, Compound, Tag};

use crate::iterator::Chunk;

const SECTOR: u64 = 4096;
const EXTERNAL: u8 = 0x80;

/// `ChunkCoordinate.fromRegionFile`: the region of `r.<x>.<z>.mca`.
pub fn region_of_file(name: &str) -> Option<(i32, i32)> {
    let inner = name.strip_prefix("r.")?.strip_suffix(".mca")?;
    let (x, z) = inner.split_once('.')?;
    Some((x.parse().ok()?, z.parse().ok()?))
}

/// Every chunk a region file holds, with its NBT, keyed by the position the chunk says it has. Unreadable chunks are
/// left out.
fn chunks(path: &Path) -> Vec<(Chunk, Compound)> {
    if !path.is_file() {
        return Vec::new();
    }
    let Some((rx, rz)) = path.file_name().and_then(|name| region_of_file(&name.to_string_lossy())) else {
        return Vec::new();
    };
    let Ok((mut region, _)) = RegionFile::open(path, Compression::Deflate) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for ox in 0..32 {
        for oz in 0..32 {
            let (x, z) = ((rx << 5) + ox, (rz << 5) + oz);
            let Ok(Some(bytes)) = region.read_chunk(x, z) else {
                continue;
            };
            if let Ok(compound) = nbt::read_named(&bytes, &mut Accounter::new(u64::MAX >> 1)) {
                found.push(((x, z), compound));
            }
        }
    }
    found
}

/// What a region file holds at one index (`RegionFile.getChunk`, `isInvalid`).
pub enum Slot {
    Missing,
    /// Unreadable: cut short, an unknown compression, a missing `.mcc` file, or broken NBT.
    Invalid,
    Data(Compound),
}

/// Every index of a region file, in order. A file Chunky would not read, too short or misnamed, holds nothing.
pub fn slots(path: &Path) -> Vec<Slot> {
    let mut slots: Vec<Slot> = (0..1024).map(|_| Slot::Missing).collect();
    let Some((rx, rz)) = path.file_name().and_then(|name| region_of_file(&name.to_string_lossy())) else {
        return slots;
    };
    if fs::metadata(path).map_or(true, |meta| !meta.is_file() || meta.len() < SECTOR) {
        return slots;
    }
    let Ok((mut region, _)) = RegionFile::open(path, Compression::Deflate) else {
        return slots;
    };
    for (index, slot) in slots.iter_mut().enumerate() {
        let (x, z) = ((rx << 5) + (index & 31) as i32, (rz << 5) + (index >> 5) as i32);
        *slot = match region.read_chunk(x, z) {
            Ok(None) => Slot::Missing,
            Err(_) => Slot::Invalid,
            Ok(Some(bytes)) => nbt::read_named(&bytes, &mut Accounter::new(u64::MAX >> 1)).map_or(Slot::Invalid, Slot::Data),
        };
    }
    slots
}

fn int(compound: &Compound, key: &str) -> Option<i32> {
    match compound.get(key) {
        Some(Tag::Int(value)) => Some(*value),
        _ => None,
    }
}

fn string<'c>(compound: &'c Compound, key: &str) -> Option<&'c str> {
    match compound.get(key) {
        Some(Tag::String(value)) => Some(value),
        _ => None,
    }
}

/// The status a chunk was saved with, under its current or older key.
fn status(compound: &Compound) -> Option<&str> {
    string(compound, "Status").or_else(|| string(compound, "status"))
}

fn is_full_status(status: Option<&str>) -> bool {
    matches!(status, Some("minecraft:full" | "full"))
}

/// `RegionStatusReader.isValid`: the chunk says it is where it was found.
pub fn is_valid(data: &Compound, x: i32, z: i32) -> bool {
    int(data, "xPos") == Some(x) && int(data, "zPos") == Some(z)
}

/// `RegionStatusReader.isFullStatus`.
pub fn is_full_status_of(data: &Compound) -> bool {
    is_full_status(status(data))
}

/// `RegionStatusReader.isFull`: full, lit and saved.
pub fn is_full(data: &Compound) -> bool {
    let lit = data.contains_key("isLightOn");
    let saved = matches!(data.get("LastUpdate"), Some(Tag::Long(update)) if *update > 0);
    is_full_status_of(data) && lit && saved
}

/// What `RegionStatusReader` learns of a region: chunks generated in full (and lit, saved, not outdated), and
/// incomplete ones.
#[derive(Debug, Default)]
pub struct RegionStatus {
    pub generated: Vec<Chunk>,
    pub incomplete: Vec<Chunk>,
}

/// `RegionStatusReader.read` over one region file. `data_version` is the game's: older chunks count as incomplete, so
/// they load and upgrade (`chunky.loadOutdatedChunks`, on by default).
pub fn read_status(path: &Path, data_version: i32) -> RegionStatus {
    let mut status_of = RegionStatus::default();
    for ((x, z), data) in chunks(path) {
        if !is_valid(&data, x, z) {
            continue;
        }
        let outdated = data_version > 0 && int(&data, "DataVersion").is_none_or(|version| version < data_version);
        if is_full(&data) && !outdated {
            status_of.generated.push((x, z));
        } else if status(&data).is_some() {
            status_of.incomplete.push((x, z));
        }
    }
    status_of
}

/// Each chunk's status and retrogen target, for the world pattern (`WorldChunkIterator`).
pub fn chunk_statuses(path: &Path) -> HashMap<Chunk, (String, Option<String>)> {
    chunks(path)
        .into_iter()
        .filter_map(|(chunk, data)| {
            let found = string(&data, "Status")?.to_owned();
            let retrogen = match data.get("retrogen") {
                Some(Tag::Compound(retrogen)) => string(retrogen, "target_status").map(str::to_owned),
                _ => None,
            };
            Some((chunk, (found, retrogen)))
        })
        .collect()
}

/// What trim filters look at (`TrimChunk`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrimChunk {
    pub inhabited_time: i64,
    pub exists: bool,
    pub last_modified: i64,
}

/// The region, POI and entity files of one region, read for trim filters (`TrimRegion`).
pub struct TrimRegion {
    inhabited: HashMap<Chunk, i64>,
    /// Each file's timestamps, or `None` where its header is unreadable.
    headers: Vec<Option<Vec<u32>>>,
}

fn header(path: &Path) -> Option<Vec<u32>> {
    let mut file = fs::File::open(path).ok()?;
    let mut bytes = vec![0; 8192];
    file.read_exact(&mut bytes).ok()?;
    let offsets = (0..1024).map(|index| u32::from_be_bytes(bytes[index * 4..index * 4 + 4].try_into().expect("4 bytes")));
    let stamps = (0..1024).map(|index| u32::from_be_bytes(bytes[4096 + index * 4..4096 + index * 4 + 4].try_into().expect("4 bytes")));
    Some(offsets.zip(stamps).map(|(offset, stamp)| if offset == 0 { u32::MAX } else { stamp }).collect())
}

fn valid(path: Option<&Path>) -> bool {
    path.and_then(|path| fs::metadata(path).ok()).is_some_and(|meta| meta.len() >= SECTOR)
}

impl TrimRegion {
    pub fn read(region: &Path, poi: Option<&Path>, entities: Option<&Path>, reads_chunk_data: bool) -> TrimRegion {
        let inhabited = if reads_chunk_data {
            chunks(region)
                .into_iter()
                .map(|(chunk, data)| (chunk, match data.get("InhabitedTime") { Some(Tag::Long(time)) => *time, _ => 0 }))
                .collect()
        } else {
            HashMap::new()
        };
        let mut headers = vec![header(region)];
        for path in [poi, entities] {
            if valid(path) {
                headers.push(path.and_then(header));
            }
        }
        TrimRegion { inhabited, headers }
    }

    pub fn chunk(&self, (x, z): Chunk) -> TrimChunk {
        let index = ((x & 31) + (z & 31) * 32) as usize;
        let (mut exists, mut unknown, mut last) = (false, false, 0i64);
        for header in &self.headers {
            match header {
                None => {
                    exists = true;
                    unknown = true;
                }
                Some(stamps) if stamps[index] != u32::MAX => {
                    exists = true;
                    if stamps[index] == 0 {
                        unknown = true;
                    }
                    last = last.max(i64::from(stamps[index]));
                }
                Some(_) => {}
            }
        }
        TrimChunk { inhabited_time: self.inhabited.get(&(x, z)).copied().unwrap_or(0), exists, last_modified: if unknown { 0 } else { last } }
    }
}

/// Clears chunks from a region file's header, and deletes their oversized `c.x.z.mcc` files (`TrimCommand.trimRegion`).
/// Answers how many held a chunk.
pub fn clear_chunks(path: &Path, chunks: &[Chunk]) -> std::io::Result<usize> {
    let mut file = OpenOptions::new().read(true).write(true).open(path)?;
    if file.metadata()?.len() < SECTOR {
        return Ok(0);
    }
    let mut cleared = 0;
    for &(x, z) in chunks {
        let location = u64::from(((x & 31) as u32 + (z & 31) as u32 * 32) * 4);
        file.seek(SeekFrom::Start(location))?;
        let mut word = [0; 4];
        file.read_exact(&mut word)?;
        let offset = u32::from_be_bytes(word);
        if offset == 0 {
            continue;
        }
        file.seek(SeekFrom::Start(u64::from(offset >> 8 & 0x00ff_ffff) * SECTOR + 4))?;
        let mut version = [0; 1];
        if file.read_exact(&mut version).is_ok() && version[0] & EXTERNAL != 0 {
            let _ = fs::remove_file(path.with_file_name(format!("c.{x}.{z}.mcc")));
        }
        file.seek(SeekFrom::Start(location))?;
        file.write_all(&[0; 4])?;
        cleared += 1;
    }
    Ok(cleared)
}
