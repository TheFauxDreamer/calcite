//! `FullDataSourceV2Repo`, `ChunkHashRepo` and `BeaconBeamRepo`: a level's `DistantHorizons.sqlite`, with DH's own
//! schema and update scripts, so the same file works under Fabric and here.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};

use crate::chunk::Beam;
use crate::dto::Dto;
use crate::pos;

/// `ISaveStructure.DATABASE_NAME`.
pub const FILE: &str = "DistantHorizons.sqlite";
/// `DatabaseUpdater.SCHEMA_TABLE_NAME`.
const SCHEMA_TABLE: &str = "Schema";

/// DH's update scripts, in `scriptList.txt` order.
const SCRIPTS: [(&str, &str); 14] = [
    ("0010-sqlite-createInitialDataTables.sql", include_str!("../sql/0010-sqlite-createInitialDataTables.sql")),
    ("0020-sqlite-createFullDataSourceV2Tables.sql", include_str!("../sql/0020-sqlite-createFullDataSourceV2Tables.sql")),
    ("0030-sqlite-changeTableJournaling.sql", include_str!("../sql/0030-sqlite-changeTableJournaling.sql")),
    ("0031-sqlite-useSqliteWalJournaling.sql", include_str!("../sql/0031-sqlite-useSqliteWalJournaling.sql")),
    ("0040-sqlite-removeRenderCache.sql", include_str!("../sql/0040-sqlite-removeRenderCache.sql")),
    ("0050-sqlite-addApplyToParentIndex.sql", include_str!("../sql/0050-sqlite-addApplyToParentIndex.sql")),
    ("0060-sqlite-createChunkHashTable.sql", include_str!("../sql/0060-sqlite-createChunkHashTable.sql")),
    ("0070-sqlite-createBeaconBeamTable.sql", include_str!("../sql/0070-sqlite-createBeaconBeamTable.sql")),
    ("0080-sqlite-addApplyToChildrenColumn.sql", include_str!("../sql/0080-sqlite-addApplyToChildrenColumn.sql")),
    ("0090-sqlite-addAdjacentFullDataColumns.sql", include_str!("../sql/0090-sqlite-addAdjacentFullDataColumns.sql")),
    ("0100-sqlite-deleteLowDetailDataForRegen.sql", include_str!("../sql/0100-sqlite-deleteLowDetailDataForRegen.sql")),
    ("0110-sqlite-addApplyToParentIndex.sql", include_str!("../sql/0110-sqlite-addApplyToParentIndex.sql")),
    ("0120-sqlite-clearChunkHashes.sql", include_str!("../sql/0120-sqlite-clearChunkHashes.sql")),
    ("0130-sqlite-regenerateOldLods.sql", include_str!("../sql/0130-sqlite-regenerateOldLods.sql")),
];

pub fn now_millis() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_millis() as i64)
}

/// A level's database.
pub struct Repo {
    connection: Connection,
}

fn key(pos: i64) -> (i32, i32, i32) {
    (i32::from(pos::detail(pos)) - i32::from(pos::SECTION_BLOCK_DETAIL_LEVEL), pos::x(pos), pos::z(pos))
}

fn section(detail: i32, x: i32, z: i32) -> i64 {
    pos::encode((detail + i32::from(pos::SECTION_BLOCK_DETAIL_LEVEL)) as u8, x, z)
}

impl Repo {
    /// Opens or creates the file and brings it up to date, as `DatabaseUpdater.runAutoUpdateScripts` does; `ran` hears
    /// each script it runs.
    pub fn open(path: &Path, ran: &mut dyn FnMut(&str)) -> rusqlite::Result<Repo> {
        let connection = Connection::open(path)?;
        connection.busy_timeout(std::time::Duration::from_secs(600))?;
        // `EDhApiDatabaseSyncMode.NORMAL`, set on every connection.
        connection.execute_batch("PRAGMA synchronous = 1;")?;
        let repo = Repo { connection };
        repo.update(ran)?;
        Ok(repo)
    }

    fn update(&self, ran: &mut dyn FnMut(&str)) -> rusqlite::Result<()> {
        let exists: i64 = self.connection.query_row(&format!("SELECT COUNT(name) as 'tableCount' FROM sqlite_master WHERE type='table' AND name='{SCHEMA_TABLE}';"), [], |row| row.get(0))?;
        if exists == 0 {
            self.connection.execute_batch(&format!(
                "CREATE TABLE {SCHEMA_TABLE} ( \n    SchemaVersionId INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL, \n    ScriptName TEXT NOT NULL UNIQUE, \n    AppliedDateTime DATETIME NOT NULL default CURRENT_TIMESTAMP \n)"
            ))?;
        }
        for (name, script) in SCRIPTS {
            let applied: i64 = self.connection.query_row(&format!("SELECT EXISTS(SELECT 1 FROM {SCHEMA_TABLE} WHERE ScriptName='{name}') as 'existingCount';"), [], |row| row.get(0))?;
            if applied != 0 {
                continue;
            }
            ran(name);
            let transact = !script.contains("--No Transactions--");
            if transact {
                self.connection.execute_batch("BEGIN;")?;
            }
            let ran = script.split("--batch--").try_for_each(|part| self.connection.execute_batch(part));
            match ran {
                Ok(()) if transact => self.connection.execute_batch("COMMIT;")?,
                Ok(()) => {}
                Err(error) => {
                    if transact {
                        let _ = self.connection.execute_batch("ROLLBACK;");
                    }
                    return Err(error);
                }
            }
            self.connection.execute(&format!("INSERT INTO {SCHEMA_TABLE} (ScriptName) VALUES('{name}');"), [])?;
        }
        Ok(())
    }

    /// `getByKey`.
    pub fn get(&self, pos: i64) -> rusqlite::Result<Option<Dto>> {
        let (detail, x, z) = key(pos);
        self.connection
            .query_row(
                "SELECT DataChecksum, Data, NorthAdjData, SouthAdjData, EastAdjData, WestAdjData, ColumnGenerationStep, ColumnWorldCompressionMode, Mapping, \
                 DataFormatVersion, CompressionMode, ApplyToParent, ApplyToChildren, Regenerate, LastModifiedUnixDateTime, CreatedUnixDateTime \
                 FROM FullData WHERE DetailLevel = ? AND PosX = ? AND PosZ = ?",
                params![detail, x, z],
                |row| {
                    let blob = |at: usize| -> rusqlite::Result<Vec<u8>> { Ok(row.get::<_, Option<Vec<u8>>>(at)?.unwrap_or_default()) };
                    let flag = |at: usize| -> rusqlite::Result<Option<bool>> { Ok(Some(row.get::<_, Option<i64>>(at)?.unwrap_or(0) == 1)) };
                    Ok(Dto {
                        pos,
                        checksum: row.get(0)?,
                        data: blob(1)?,
                        edges: [blob(2)?, blob(3)?, blob(4)?, blob(5)?],
                        gen_steps: blob(6)?,
                        world_compression: blob(7)?,
                        mapping: blob(8)?,
                        format: row.get::<_, Option<i64>>(9)?.unwrap_or(0) as i8,
                        compression: row.get::<_, Option<i64>>(10)?.unwrap_or(0) as i8,
                        apply_to_parent: flag(11)?,
                        apply_to_children: flag(12)?,
                        regenerate: flag(13)?,
                        last_modified: row.get(14)?,
                        created: row.get(15)?,
                    })
                },
            )
            .optional()
    }

    /// `save`: the upsert, which only overwrites the flags the section has an opinion on, and stamps the row now.
    pub fn save(&self, dto: &Dto) -> rusqlite::Result<()> {
        let (detail, x, z) = key(dto.pos);
        let mut sql = String::from(
            "INSERT INTO FullData (\n   DetailLevel, PosX, PosZ, \n   MinY, DataChecksum, \n   Data, ColumnGenerationStep, ColumnWorldCompressionMode, Mapping, \n   \
             NorthAdjData, SouthAdjData, EastAdjData, WestAdjData, \n   DataFormatVersion, CompressionMode, ApplyToParent, ApplyToChildren, Regenerate, \n   \
             LastModifiedUnixDateTime, CreatedUnixDateTime) \nVALUES( \n    ?, ?, ?, \n    ?, ?, \n    ?, ?, ?, ?, \n    ?, ?, ?, ?, \n    ?, ?, ?, ?, ?, \n    ?, ? \n) \n\
             ON CONFLICT(DetailLevel, PosX, PosZ) DO UPDATE SET \n    DataChecksum = excluded.DataChecksum \n   ,Data = excluded.Data \n   \
             ,ColumnGenerationStep = excluded.ColumnGenerationStep \n   ,ColumnWorldCompressionMode = excluded.ColumnWorldCompressionMode \n   ,Mapping = excluded.Mapping \n   \
             ,NorthAdjData = excluded.NorthAdjData, SouthAdjData = excluded.SouthAdjData \n   ,EastAdjData = excluded.EastAdjData, WestAdjData = excluded.WestAdjData \n   \
             ,DataFormatVersion = excluded.DataFormatVersion \n   ,CompressionMode = excluded.CompressionMode \n",
        );
        if dto.apply_to_parent.is_some() {
            sql.push_str("   ,ApplyToParent = excluded.ApplyToParent \n");
        }
        if dto.apply_to_children.is_some() {
            sql.push_str("   ,ApplyToChildren = excluded.ApplyToChildren \n");
        }
        if dto.regenerate.is_some() {
            sql.push_str("   ,Regenerate = excluded.Regenerate \n");
        }
        sql.push_str("   ,LastModifiedUnixDateTime = excluded.LastModifiedUnixDateTime \n");
        let now = now_millis();
        self.connection.execute(
            &sql,
            params![
                detail,
                x,
                z,
                0,
                dto.checksum,
                dto.data,
                dto.gen_steps,
                dto.world_compression,
                dto.mapping,
                dto.edges[0],
                dto.edges[1],
                dto.edges[2],
                dto.edges[3],
                i64::from(dto.format),
                i64::from(dto.compression),
                dto.apply_to_parent.unwrap_or(false),
                dto.apply_to_children.unwrap_or(false),
                dto.regenerate.unwrap_or(false),
                now,
                now
            ],
        )?;
        Ok(())
    }

    pub fn delete(&self, pos: i64) -> rusqlite::Result<()> {
        let (detail, x, z) = key(pos);
        self.connection.execute("DELETE FROM FullData WHERE DetailLevel = ? AND PosX = ? AND PosZ = ?", params![detail, x, z])?;
        Ok(())
    }

    /// `getTimestampForPos`.
    pub fn timestamp(&self, pos: i64) -> rusqlite::Result<Option<i64>> {
        let (detail, x, z) = key(pos);
        self.connection.query_row("SELECT LastModifiedUnixDateTime FROM FullData WHERE DetailLevel = ? AND PosX = ? AND PosZ = ?;", params![detail, x, z], |row| row.get(0)).optional()
    }

    fn set_flag(&self, column: &str, pos: i64, value: bool) -> rusqlite::Result<()> {
        let (detail, x, z) = key(pos);
        self.connection.execute(&format!("UPDATE FullData \nSET {column} = ? \nWHERE DetailLevel = ? AND PosX = ? AND PosZ = ?"), params![value, detail, x, z])?;
        Ok(())
    }

    pub fn set_apply_to_parent(&self, pos: i64, value: bool) -> rusqlite::Result<()> {
        self.set_flag("ApplyToParent", pos, value)
    }

    pub fn set_apply_to_children(&self, pos: i64, value: bool) -> rusqlite::Result<()> {
        self.set_flag("ApplyToChildren", pos, value)
    }

    fn positions_where(&self, column: &str, target: (i32, i32), limit: usize) -> rusqlite::Result<Vec<i64>> {
        let sql = format!(
            "SELECT DetailLevel, PosX, PosZ,    abs((PosX << (6 + DetailLevel)) - ?) + abs((PosZ << (6 + DetailLevel)) - ?) AS Distance FROM FullData WHERE {column} = 1 ORDER BY Distance ASC LIMIT ?; "
        );
        let mut statement = self.connection.prepare_cached(&sql)?;
        let rows = statement.query_map(params![target.0, target.1, limit as i64], |row| Ok(section(row.get(0)?, row.get(1)?, row.get(2)?)))?;
        rows.collect()
    }

    /// `getParentPositionsToUpdate`.
    pub fn parents_to_update(&self, target: (i32, i32), limit: usize) -> rusqlite::Result<Vec<i64>> {
        self.positions_where("ApplyToParent", target, limit)
    }

    /// `getChildPositionsToUpdate`.
    pub fn children_to_update(&self, target: (i32, i32), limit: usize) -> rusqlite::Result<Vec<i64>> {
        self.positions_where("ApplyToChildren", target, limit)
    }

    /// `ChunkHashRepo.getByKey`.
    pub fn chunk_hash(&self, x: i32, z: i32) -> rusqlite::Result<Option<i32>> {
        self.connection.query_row("SELECT ChunkHash FROM ChunkHash WHERE ChunkPosX = ? AND ChunkPosZ = ?", params![x, z], |row| row.get(0)).optional()
    }

    /// `ChunkHashRepo.save`.
    pub fn save_chunk_hash(&self, x: i32, z: i32, hash: i32) -> rusqlite::Result<()> {
        let now = now_millis();
        self.connection.execute(
            "INSERT INTO ChunkHash (\n   ChunkPosX, ChunkPosZ, \n   ChunkHash, \n   LastModifiedUnixDateTime, CreatedUnixDateTime) \nVALUES( \n    ?, ?, \n    ?, \n    ?, ? \n) \n\
             ON CONFLICT(ChunkPosX, ChunkPosZ) DO UPDATE SET \n    ChunkHash = excluded.ChunkHash \n   ,LastModifiedUnixDateTime = excluded.LastModifiedUnixDateTime",
            params![x, z, hash, now, now],
        )?;
        Ok(())
    }

    /// `getAllBeamsInBlockPosRange`, both ends included.
    pub fn beams_between(&self, (min_x, max_x): (i32, i32), (min_z, max_z): (i32, i32)) -> rusqlite::Result<Vec<Beam>> {
        let mut statement = self.connection.prepare_cached("SELECT BlockPosX, BlockPosY, BlockPosZ, ColorR, ColorG, ColorB FROM BeaconBeam WHERE ? <= BlockPosX AND BlockPosX <= ? AND ? <= BlockPosZ AND BlockPosZ <= ?")?;
        let rows = statement.query_map(params![min_x, max_x, min_z, max_z], |row| {
            Ok(Beam { pos: [row.get(0)?, row.get(1)?, row.get(2)?], color: [row.get::<_, i64>(3)? as u8, row.get::<_, i64>(4)? as u8, row.get::<_, i64>(5)? as u8] })
        })?;
        rows.collect()
    }

    /// `getAllBeamsForPos` of a section.
    pub fn beams_for_section(&self, section: i64) -> rusqlite::Result<Vec<Beam>> {
        let (min_x, min_z) = (pos::min_block_x(section), pos::min_block_z(section));
        let width = pos::block_width(section);
        self.beams_between((min_x, min_x + width), (min_z, min_z + width))
    }

    pub fn save_beam(&self, beam: &Beam) -> rusqlite::Result<()> {
        let now = now_millis();
        let [x, y, z] = beam.pos;
        self.connection.execute(
            "INSERT INTO BeaconBeam (\n   BlockPosX, BlockPosY, BlockPosZ, \n   ColorR, ColorG, ColorB, \n   LastModifiedUnixDateTime, CreatedUnixDateTime) \nVALUES( \n    ?, ?, ?, \n    ?, ?, ?, \n    ?, ? \n) \n\
             ON CONFLICT(BlockPosX, BlockPosY, BlockPosZ) DO UPDATE SET\n    ColorR = excluded.ColorR \n   ,ColorG = excluded.ColorG \n   ,ColorB = excluded.ColorB \n   ,LastModifiedUnixDateTime = excluded.LastModifiedUnixDateTime",
            params![x, y, z, beam.color[0], beam.color[1], beam.color[2], now, now],
        )?;
        Ok(())
    }

    pub fn delete_beam(&self, [x, y, z]: [i32; 3]) -> rusqlite::Result<()> {
        self.connection.execute("DELETE FROM BeaconBeam WHERE BlockPosX = ? AND BlockPosY = ? AND BlockPosZ = ?", params![x, y, z])?;
        Ok(())
    }

    /// Runs `work` in one transaction, as `onDataSourceSaveAsync` saves a section's chunk hashes.
    pub fn in_transaction(&self, work: impl FnOnce(&Repo) -> rusqlite::Result<()>) -> rusqlite::Result<()> {
        self.connection.execute_batch("BEGIN;")?;
        match work(self) {
            Ok(()) => self.connection.execute_batch("COMMIT;"),
            Err(error) => {
                let _ = self.connection.execute_batch("ROLLBACK;");
                Err(error)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_database_takes_every_script() {
        let folder = std::env::temp_dir().join(format!("calcite-dh-repo-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join(FILE);
        let _ = std::fs::remove_file(&path);
        let mut scripts = 0;
        let repo = Repo::open(&path, &mut |_| scripts += 1).unwrap();
        assert_eq!(scripts, 14);
        let count: i64 = repo.connection.query_row("SELECT COUNT(*) FROM Schema", [], |row| row.get(0)).unwrap();
        assert_eq!(count, 14);
        let dto = Dto { pos: pos::encode(6, -2, 3), checksum: 7, format: 3, compression: 4, apply_to_parent: Some(true), last_modified: 1, created: 1, ..Dto::default() };
        repo.save(&dto).unwrap();
        let stored = repo.get(dto.pos).unwrap().unwrap();
        assert_eq!((stored.checksum, stored.apply_to_parent, stored.apply_to_children), (7, Some(true), Some(false)));
        assert_eq!(repo.parents_to_update((0, 0), 10).unwrap(), vec![dto.pos]);
        drop(repo);
        assert!(Repo::open(&path, &mut |name| panic!("{name} ran again")).is_ok());
        let _ = std::fs::remove_dir_all(&folder);
    }
}
