//! `FullDataSourceV2DTO`: a section as it is stored and sent, each part compressed apart, and the compressions
//! `EDhApiDataCompressionMode` names.

use std::io::{Read, Write};

use crate::blocks::Palette;
use crate::pos::{WIDTH, point};
use crate::source::{DataSource, Edge, IdMap, index, step};

/// `DATA_FORMAT.V1_NO_ADJACENT_DATA`.
pub const FORMAT_V1: i8 = 1;
/// `DATA_FORMAT.V3_LATEST`.
pub const FORMAT_LATEST: i8 = 3;
/// `FullDataPointIdMap.BLOCK_STATE_SEPARATOR_STRING`.
const SEPARATOR: &str = "_DH-BSW_";

/// `EDhApiDataCompressionMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compression {
    Uncompressed = 0,
    Lz4 = 1,
    ZstdStream = 2,
    Lzma2 = 3,
    ZstdBlock = 4,
}

impl Compression {
    pub fn from_value(value: i8) -> Option<Compression> {
        Some(match value {
            0 => Compression::Uncompressed,
            1 => Compression::Lz4,
            2 => Compression::ZstdStream,
            3 => Compression::Lzma2,
            4 => Compression::ZstdBlock,
            _ => return None,
        })
    }

    pub fn parse(name: &str) -> Option<Compression> {
        Some(match name {
            "UNCOMPRESSED" => Compression::Uncompressed,
            "LZ4" => Compression::Lz4,
            "Z_STD_STREAM" => Compression::ZstdStream,
            "LZMA2" => Compression::Lzma2,
            "Z_STD_BLOCK" => Compression::ZstdBlock,
            _ => return None,
        })
    }

    /// `DhDataOutputStream`'s compressors; Z_STD_STREAM only reads.
    pub fn compress(self, bytes: &[u8]) -> Result<Vec<u8>, String> {
        match self {
            Compression::Uncompressed => Ok(bytes.to_vec()),
            Compression::ZstdBlock => zstd::bulk::compress(bytes, 3).map_err(|error| error.to_string()),
            Compression::Lz4 => {
                let info = lz4_flex::frame::FrameInfo::new().block_size(lz4_flex::frame::BlockSize::Max64KB).block_mode(lz4_flex::frame::BlockMode::Independent);
                let mut encoder = lz4_flex::frame::FrameEncoder::with_frame_info(info, Vec::new());
                encoder.write_all(bytes).map_err(|error| error.to_string())?;
                encoder.finish().map_err(|error| error.to_string())
            }
            Compression::Lzma2 => {
                let stream = xz2::stream::Stream::new_easy_encoder(3, xz2::stream::Check::Crc64).map_err(|error| error.to_string())?;
                let mut encoder = xz2::write::XzEncoder::new_stream(Vec::new(), stream);
                encoder.write_all(bytes).map_err(|error| error.to_string())?;
                encoder.finish().map_err(|error| error.to_string())
            }
            Compression::ZstdStream => Err("Z_STD_STREAM is deprecated and shouldn't be used for encoding. The faster block encoding format should be used instead.".to_owned()),
        }
    }

    /// `DhDataInputStream`.
    pub fn decompress(self, bytes: &[u8]) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        let read = match self {
            Compression::Uncompressed => return Ok(bytes.to_vec()),
            Compression::ZstdBlock | Compression::ZstdStream => return zstd::stream::decode_all(bytes).map_err(|error| error.to_string()),
            Compression::Lz4 => lz4_flex::frame::FrameDecoder::new(bytes).read_to_end(&mut out),
            Compression::Lzma2 => xz2::read::XzDecoder::new(bytes).read_to_end(&mut out),
        };
        read.map(|_| out).map_err(|error| error.to_string())
    }
}

/// A section's stored or sent form.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Dto {
    pub pos: i64,
    pub checksum: i32,
    pub data: Vec<u8>,
    /// North, south, east and west.
    pub edges: [Vec<u8>; 4],
    pub gen_steps: Vec<u8>,
    pub world_compression: Vec<u8>,
    pub mapping: Vec<u8>,
    pub format: i8,
    pub compression: i8,
    pub apply_to_parent: Option<bool>,
    pub apply_to_children: Option<bool>,
    pub regenerate: Option<bool>,
    pub last_modified: i64,
    pub created: i64,
}

/// Why a stored section cannot be read: DH deletes it for `Corrupted`, and only logs the others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadError {
    Corrupted(String),
    Format(String),
    Io(String),
}

/// The bytes a `DataOutputStream` writes.
#[derive(Default)]
struct Out(Vec<u8>);

impl Out {
    fn varint(&mut self, mut value: u32) {
        while value >= 128 {
            self.0.push((value | 128) as u8);
            value >>= 7;
        }
        self.0.push(value as u8);
    }

    fn int(&mut self, value: i32) {
        self.0.extend_from_slice(&value.to_be_bytes());
    }

    /// `writeUTF`: modified UTF-8 after its length.
    fn utf(&mut self, text: &str) {
        let mut bytes = Vec::new();
        for unit in text.encode_utf16() {
            match unit {
                0x0001..=0x007f => bytes.push(unit as u8),
                0x0000 | 0x0080..=0x07ff => bytes.extend_from_slice(&[0xc0 | (unit >> 6) as u8, 0x80 | (unit & 0x3f) as u8]),
                _ => bytes.extend_from_slice(&[0xe0 | (unit >> 12) as u8, 0x80 | ((unit >> 6) & 0x3f) as u8, 0x80 | (unit & 0x3f) as u8]),
            }
        }
        self.0.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
        self.0.extend_from_slice(&bytes);
    }
}

/// The bytes a `DataInputStream` reads; running out is an `EOFException`.
struct In<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl In<'_> {
    fn byte(&mut self) -> Result<u8, ReadError> {
        let byte = *self.bytes.get(self.at).ok_or_else(|| ReadError::Corrupted("java.io.EOFException".to_owned()))?;
        self.at += 1;
        Ok(byte)
    }

    fn take(&mut self, count: usize) -> Result<&[u8], ReadError> {
        let end = self.at.checked_add(count).filter(|&end| end <= self.bytes.len()).ok_or_else(|| ReadError::Corrupted("java.io.EOFException".to_owned()))?;
        let taken = &self.bytes[self.at..end];
        self.at = end;
        Ok(taken)
    }

    fn short(&mut self) -> Result<i16, ReadError> {
        Ok(i16::from_be_bytes([self.byte()?, self.byte()?]))
    }

    fn int(&mut self) -> Result<i32, ReadError> {
        Ok(i32::from_be_bytes(self.take(4)?.try_into().expect("four bytes")))
    }

    fn long(&mut self) -> Result<i64, ReadError> {
        Ok(i64::from_be_bytes(self.take(8)?.try_into().expect("eight bytes")))
    }

    fn varint(&mut self) -> Result<u32, ReadError> {
        let mut value = 0u32;
        let mut shift = 0;
        loop {
            if shift >= 32 {
                return Err(ReadError::Io("invalid varint".to_owned()));
            }
            let byte = self.byte()?;
            value |= u32::from(byte & 127) << shift;
            shift += 7;
            if byte & 128 == 0 {
                return Ok(value);
            }
        }
    }
}

fn zigzag_encode(value: i32) -> u32 {
    ((value << 1) ^ (value >> 31)) as u32
}

fn zigzag_decode(value: u32) -> i32 {
    ((value >> 1) as i32) ^ -((value & 1) as i32)
}

/// The columns a blob holds: the inner columns, or one edge strip.
fn blob_bounds(edge: Option<Edge>) -> (usize, usize, usize, usize) {
    edge.map_or((1, WIDTH - 1, 1, WIDTH - 1), Edge::bounds)
}

fn blob_columns(edge: Option<Edge>) -> impl Iterator<Item = usize> {
    let (min_x, max_x, min_z, max_z) = blob_bounds(edge);
    (min_x..max_x).flat_map(move |x| (min_z..max_z).map(move |z| index(x, z)))
}

/// `writeDataSourceDataArrayToBlobV2`: counts, then ids with flags, heights, bottom-y corrections and lights, each
/// pass over every column.
fn write_columns(columns: &[Vec<i64>], edge: Option<Edge>) -> Vec<u8> {
    let mut out = Out::default();
    for column in blob_columns(edge) {
        out.varint(columns[column].len() as u32);
    }
    let mut previous_bottom = 0;
    for column in blob_columns(edge) {
        for &value in &columns[column] {
            let bottom = point::bottom_y(value);
            let has_light = (point::block_light(value) | point::sky_light(value)) != 0;
            let discontinuous = bottom != previous_bottom - point::height(value);
            previous_bottom = bottom;
            out.varint(((point::id(value) as u32) << 2) | if has_light { 2 } else { 0 } | u32::from(discontinuous));
        }
    }
    for column in blob_columns(edge) {
        for &value in &columns[column] {
            out.varint(point::height(value) as u32);
        }
    }
    let mut previous_bottom = 0;
    for column in blob_columns(edge) {
        for &value in &columns[column] {
            let bottom = point::bottom_y(value);
            let expected = previous_bottom - point::height(value);
            if bottom != expected {
                out.varint(zigzag_encode(bottom - expected));
            }
            previous_bottom = bottom;
        }
    }
    for column in blob_columns(edge) {
        for &value in &columns[column] {
            let packed = (point::block_light(value) << 4) | point::sky_light(value);
            if packed != 0 {
                out.0.push(packed);
            }
        }
    }
    out.0
}

/// `readBlobToDataSourceDataArrayV2`.
fn read_columns(bytes: &[u8], columns: &mut [Vec<i64>], edge: Option<Edge>) -> Result<(), ReadError> {
    let mut input = In { bytes, at: 0 };
    for column in blob_columns(edge) {
        let count = input.varint()? as usize;
        columns[column] = vec![0; count];
    }
    for column in blob_columns(edge) {
        for value in columns[column].iter_mut() {
            let encoded = input.varint()?;
            *value = point::encode((encoded >> 2) as i32, 1, (encoded & 1) as i32, (encoded & 2) as u8, 0);
        }
    }
    for column in blob_columns(edge) {
        for value in columns[column].iter_mut() {
            let height = input.varint()? as i32;
            *value = point::set_height(*value, height);
        }
    }
    let mut previous_bottom = 0;
    for column in blob_columns(edge) {
        for value in columns[column].iter_mut() {
            let error = if point::bottom_y(*value) != 0 { zigzag_decode(input.varint()?) } else { 0 };
            let bottom = previous_bottom - point::height(*value) + error;
            *value = point::set_bottom_y(*value, bottom);
            previous_bottom = bottom;
        }
    }
    for column in blob_columns(edge) {
        for value in columns[column].iter_mut() {
            let (mut sky, mut block) = (0, 0);
            if point::block_light(*value) != 0 {
                let packed = input.byte()?;
                sky = packed & 0xf;
                block = ((packed as i8) >> 4) as u8 & 0xf;
            }
            *value = point::set_sky_light(point::set_block_light(*value, block), sky);
        }
    }
    Ok(())
}

/// `readBlobToDataSourceDataArrayV1`: each column's length then its points, in index order.
fn read_columns_v1(bytes: &[u8], columns: &mut [Vec<i64>]) -> Result<(), ReadError> {
    let mut input = In { bytes, at: 0 };
    for (at, column) in columns.iter_mut().enumerate() {
        let length = input.short()?;
        if length < 0 {
            return Err(ReadError::Corrupted(format!("Read DataSource Blob data at index [{at}], column length [{length}] should be greater than zero.")));
        }
        *column = (0..length).map(|_| input.long()).collect::<Result<_, _>>()?;
    }
    Ok(())
}

/// `FullDataPointIdMap.serialize`.
fn write_mapping(mapping: &IdMap, palette: &Palette) -> Vec<u8> {
    let mut out = Out::default();
    out.int(mapping.len() as i32);
    for &(biome, block) in mapping.pairs() {
        out.utf(&format!("{}{SEPARATOR}{}", palette.biome(biome).serial, palette.block(block).serial));
    }
    out.0
}

/// `splitCharArray`'s search for the separator, which starts over after a partial match without looking at that
/// character again.
fn find_separator(text: &[char]) -> Option<usize> {
    let separator: Vec<char> = SEPARATOR.chars().collect();
    let mut start = None;
    let mut matched = 0;
    for (at, &character) in text.iter().enumerate() {
        if character == separator[matched] {
            if matched == 0 {
                start = Some(at);
            }
            matched += 1;
            if matched == separator.len() {
                return start;
            }
        } else {
            start = None;
            matched = 0;
        }
    }
    None
}

/// `FullDataPointIdMap.deserialize`: each string's bytes as Latin-1 characters, the pairs as found, duplicates kept.
fn read_mapping(bytes: &[u8], palette: &Palette) -> Result<IdMap, ReadError> {
    let mut input = In { bytes, at: 0 };
    let count = input.int()?;
    if count < 0 {
        return Err(ReadError::Corrupted(format!("FullDataPointIdMap deserialize entry count should have a number greater than or equal to 0, returned value [{count}].")));
    }
    let mut pairs = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let length = usize::from(u16::from_be_bytes([input.byte()?, input.byte()?]));
        let text: Vec<char> = input.take(length)?.iter().map(|&byte| char::from(byte)).collect();
        let Some(start) = find_separator(&text) else {
            let shown: String = text.iter().collect();
            return Err(ReadError::Corrupted(format!("Failed to deserialize BiomeBlockStateEntry [{shown}], unable to find separator.")));
        };
        let biome: String = text[..start].iter().collect();
        let block: String = text[start + SEPARATOR.len()..].iter().collect();
        pairs.push((palette.read_biome(&biome), palette.read_block(&block)));
    }
    Ok(IdMap::read(pairs))
}

impl Dto {
    /// `CreateFromDataSource`.
    pub fn of(source: &mut DataSource, palette: &Palette, compression: Compression) -> Result<Dto, String> {
        let gen_steps: Vec<u8> = source.gen_steps.iter().map(|&value| value as u8).collect();
        let world_compression: Vec<u8> = source.world_compression.iter().map(|&value| value as u8).collect();
        let edges = [Edge::North, Edge::South, Edge::East, Edge::West];
        Ok(Dto {
            data: compression.compress(&write_columns(&source.columns, None))?,
            gen_steps: compression.compress(&gen_steps)?,
            world_compression: compression.compress(&world_compression)?,
            mapping: compression.compress(&write_mapping(&source.mapping, palette))?,
            edges: [
                compression.compress(&write_columns(&source.columns, Some(edges[0])))?,
                compression.compress(&write_columns(&source.columns, Some(edges[1])))?,
                compression.compress(&write_columns(&source.columns, Some(edges[2])))?,
                compression.compress(&write_columns(&source.columns, Some(edges[3])))?,
            ],
            pos: source.pos,
            checksum: source.hash_code(),
            format: FORMAT_LATEST,
            compression: compression as i8,
            last_modified: source.last_modified,
            created: source.created,
            apply_to_parent: source.apply_to_parent,
            apply_to_children: source.apply_to_children,
            regenerate: source.regenerate_leaf,
        })
    }

    /// `populateDataSource` for the whole section.
    pub fn to_source(&self, palette: &Palette) -> Result<DataSource, ReadError> {
        if !(1..=3).contains(&self.format) {
            return Err(ReadError::Format(format!("Data source population only supports formats: [1,2,3], data format found: [{}].", self.format)));
        }
        let compression = Compression::from_value(self.compression).ok_or_else(|| ReadError::Corrupted(format!("java.lang.IllegalArgumentException: No compression mode with the value [{}]", self.compression)))?;
        let unpack = |bytes: &[u8]| compression.decompress(bytes).map_err(ReadError::Io);
        let mut source = DataSource::empty(self.pos);
        for column in &mut source.columns {
            *column = vec![point::EMPTY];
        }
        let steps = unpack(&self.gen_steps)?;
        if steps.len() < WIDTH * WIDTH {
            return Err(ReadError::Corrupted("java.io.EOFException".to_owned()));
        }
        source.gen_steps = steps[..WIDTH * WIDTH].iter().map(|&value| value as i8).collect();
        if self.format < FORMAT_LATEST {
            for value in &mut source.gen_steps {
                if *value >= step::FEATURES {
                    *value = step::SURFACE;
                }
            }
        }
        let modes = unpack(&self.world_compression)?;
        if modes.len() < WIDTH * WIDTH {
            return Err(ReadError::Corrupted("java.io.EOFException".to_owned()));
        }
        source.world_compression = modes[..WIDTH * WIDTH].iter().map(|&value| value as i8).collect();
        if self.format == FORMAT_V1 {
            read_columns_v1(&unpack(&self.data)?, &mut source.columns)?;
        } else {
            read_columns(&unpack(&self.data)?, &mut source.columns, None)?;
            for (edge, bytes) in Edge::ALL.into_iter().zip(&self.edges) {
                read_columns(&unpack(bytes)?, &mut source.columns, Some(edge))?;
            }
        }
        source.mapping = read_mapping(&unpack(&self.mapping)?, palette)?;
        source.last_modified = self.last_modified;
        source.created = self.created;
        source.is_empty = false;
        if self.apply_to_parent.is_some() {
            source.apply_to_parent = self.apply_to_parent;
        }
        if self.apply_to_children.is_some() {
            source.apply_to_children = self.apply_to_children;
        }
        if self.regenerate.is_some() {
            source.regenerate_leaf = self.regenerate;
        }
        Ok(source)
    }

    /// `encode`, as a payload's buffer carries it.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&self.pos.to_be_bytes());
        out.extend_from_slice(&self.checksum.to_be_bytes());
        for blob in [&self.data, &self.edges[0], &self.edges[1], &self.edges[2], &self.edges[3], &self.gen_steps, &self.world_compression, &self.mapping] {
            out.extend_from_slice(&(blob.len() as i32).to_be_bytes());
            out.extend_from_slice(blob);
        }
        out.push(self.format as u8);
        out.push(self.compression as u8);
        for flag in [self.apply_to_parent, self.apply_to_children, self.regenerate] {
            out.push(u8::from(flag.unwrap_or(false)));
        }
        out.extend_from_slice(&self.last_modified.to_be_bytes());
        out.extend_from_slice(&self.created.to_be_bytes());
        out
    }

    /// `decode`.
    pub fn decode(bytes: &[u8]) -> Result<Dto, ReadError> {
        let mut input = In { bytes, at: 0 };
        let pos = input.long()?;
        let checksum = input.int()?;
        let blob = |input: &mut In| -> Result<Vec<u8>, ReadError> {
            let length = input.int()?;
            Ok(input.take(usize::try_from(length).map_err(|_| ReadError::Corrupted(format!("negative length {length}")))?)?.to_vec())
        };
        let data = blob(&mut input)?;
        let edges = [blob(&mut input)?, blob(&mut input)?, blob(&mut input)?, blob(&mut input)?];
        let gen_steps = blob(&mut input)?;
        let world_compression = blob(&mut input)?;
        let mapping = blob(&mut input)?;
        let format = input.byte()? as i8;
        let compression = input.byte()? as i8;
        let apply_to_parent = Some(input.byte()? != 0);
        let apply_to_children = Some(input.byte()? != 0);
        let regenerate = Some(input.byte()? != 0);
        Ok(Dto { pos, checksum, data, edges, gen_steps, world_compression, mapping, format, compression, apply_to_parent, apply_to_children, regenerate, last_modified: input.long()?, created: input.long()? })
    }
}

/// The mapping's strings as stored, for a reader without the server's registries.
fn mapping_strings(bytes: &[u8]) -> Result<Vec<String>, ReadError> {
    let mut input = In { bytes, at: 0 };
    let count = input.int()?;
    (0..count.max(0))
        .map(|_| {
            let length = usize::from(u16::from_be_bytes([input.byte()?, input.byte()?]));
            Ok(input.take(length)?.iter().map(|&byte| char::from(byte)).collect())
        })
        .collect()
}

/// FNV-1a over data points.
fn digest(values: impl Iterator<Item = i64>) -> u32 {
    values.fold(0x811c_9dc5u32, |hash, value| value.to_le_bytes().iter().fold(hash, |hash, &byte| (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)))
}

/// A sent section in one line for test transcripts: its header, its mapping, and a digest of each chunk's columns,
/// without the clock's timestamps.
pub fn describe(bytes: &[u8]) -> String {
    let render = || -> Result<String, ReadError> {
        let dto = Dto::decode(bytes)?;
        let compression = Compression::from_value(dto.compression).ok_or_else(|| ReadError::Corrupted("compression".to_owned()))?;
        let unpack = |bytes: &[u8]| compression.decompress(bytes).map_err(ReadError::Io);
        let mut columns = vec![vec![point::EMPTY]; WIDTH * WIDTH];
        read_columns(&unpack(&dto.data)?, &mut columns, None)?;
        for (edge, blob) in Edge::ALL.into_iter().zip(&dto.edges) {
            read_columns(&unpack(blob)?, &mut columns, Some(edge))?;
        }
        let tally = |values: &[u8]| {
            let mut counts: std::collections::BTreeMap<i8, usize> = std::collections::BTreeMap::new();
            for &value in values {
                *counts.entry(value as i8).or_default() += 1;
            }
            counts
        };
        let mut chunks = Vec::new();
        for chunk_x in 0..4 {
            for chunk_z in 0..4 {
                let points = (chunk_x * 16..chunk_x * 16 + 16).flat_map(|x| (chunk_z * 16..chunk_z * 16 + 16).map(move |z| index(x, z)));
                let all: Vec<i64> = points.flat_map(|at| columns[at].iter().copied()).collect();
                chunks.push(format!("{}:{:08x}", all.len(), digest(all.iter().copied())));
            }
        }
        Ok(format!(
            "section {} checksum {} format {} compression {:?} parent {:?} children {:?} regenerate {:?} steps {:?} worlds {:?} mapping {:?} chunks [{}]",
            crate::pos::describe(dto.pos),
            dto.checksum,
            dto.format,
            compression,
            dto.apply_to_parent,
            dto.apply_to_children,
            dto.regenerate,
            tally(&unpack(&dto.gen_steps)?),
            tally(&unpack(&dto.world_compression)?),
            mapping_strings(&unpack(&dto.mapping)?)?,
            chunks.join(" ")
        ))
    };
    render().unwrap_or_else(|error| format!("unreadable section {error:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varints_and_zigzag_match_dh() {
        let mut out = Out::default();
        out.varint(300);
        assert_eq!(out.0, [0xac, 0x02]);
        assert_eq!(zigzag_decode(zigzag_encode(-5)), -5);
        assert_eq!(zigzag_encode(-1), 1);
    }

    #[test]
    fn separator_search_is_dh_s() {
        let chars = |text: &str| text.chars().collect::<Vec<char>>();
        assert_eq!(find_separator(&chars("minecraft:plains_DH-BSW_AIR")), Some(16));
        assert_eq!(find_separator(&chars("dark_forest_DH-BSW_x")), Some(11));
        assert_eq!(find_separator(&chars("odd__DH-BSW_x")), None);
    }

    #[test]
    fn every_compression_round_trips() {
        let bytes: Vec<u8> = (0..5000u32).map(|value| (value % 7) as u8).collect();
        for compression in [Compression::Uncompressed, Compression::Lz4, Compression::Lzma2, Compression::ZstdBlock] {
            let packed = compression.compress(&bytes).unwrap();
            assert_eq!(compression.decompress(&packed).unwrap(), bytes, "{compression:?}");
        }
    }

    #[test]
    fn columns_round_trip() {
        let mut columns = vec![Vec::new(); WIDTH * WIDTH];
        columns[index(5, 9)] = vec![point::encode(3, 10, 70, 0, 15), point::encode(1, 70, 0, 4, 0)];
        columns[index(0, 9)] = vec![point::encode(2, 80, 0, 0, 15)];
        let mut read = vec![vec![point::EMPTY]; WIDTH * WIDTH];
        read_columns(&write_columns(&columns, None), &mut read, None).unwrap();
        for edge in Edge::ALL {
            read_columns(&write_columns(&columns, Some(edge)), &mut read, Some(edge)).unwrap();
        }
        assert_eq!(read[index(5, 9)], columns[index(5, 9)]);
        assert_eq!(read[index(0, 9)], columns[index(0, 9)]);
    }
}
