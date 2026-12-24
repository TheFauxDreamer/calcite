//! `DhSectionPos` and `FullDataPointUtil`: section positions packed in a long, and LOD data points packed in a long.

/// `SECTION_MINIMUM_DETAIL_LEVEL`, also `SECTION_BLOCK_DETAIL_LEVEL`: a section of 64×64 block columns.
pub const SECTION_BLOCK_DETAIL_LEVEL: u8 = 6;
/// `FullDataSourceV2.WIDTH`: columns per side of a data source.
pub const WIDTH: usize = 64;
/// `NUMB_OF_CHUNKS_WIDE`.
pub const CHUNKS_WIDE: i32 = 4;
const X_WIDTH: u32 = 28;
const POS_X_OFFSET: u32 = 8;
const POS_Z_OFFSET: u32 = 8 + X_WIDTH;
const POS_MASK: i64 = (1 << X_WIDTH) - 1;

/// `DhSectionPos.encode`.
pub fn encode(detail: u8, x: i32, z: i32) -> i64 {
    i64::from(detail & 0x7f) | ((i64::from(x) & POS_MASK) << POS_X_OFFSET) | ((i64::from(z) & POS_MASK) << POS_Z_OFFSET)
}

pub fn detail(pos: i64) -> u8 {
    (pos & 0x7f) as u8
}

/// The 28-bit signed x, sign-extended.
pub fn x(pos: i64) -> i32 {
    ((((pos >> POS_X_OFFSET) & POS_MASK) as i32) << 4) >> 4
}

pub fn z(pos: i64) -> i32 {
    ((((pos >> POS_Z_OFFSET) & POS_MASK) as i32) << 4) >> 4
}

/// `getXOrZSectionPosFromChunkOrBlockPos` for a chunk coordinate.
pub fn section_of_chunk(chunk: i32) -> i32 {
    if chunk < 0 { (chunk + 1) / CHUNKS_WIDE - 1 } else { chunk / CHUNKS_WIDE }
}

/// The detail-6 section holding a chunk.
pub fn of_chunk(chunk_x: i32, chunk_z: i32) -> i64 {
    encode(SECTION_BLOCK_DETAIL_LEVEL, section_of_chunk(chunk_x), section_of_chunk(chunk_z))
}

/// `getParentPos`.
pub fn parent(pos: i64) -> i64 {
    encode(detail(pos) + 1, x(pos) >> 1, z(pos) >> 1)
}

/// `getChildByIndex`.
pub fn child(pos: i64, index: i32) -> i64 {
    encode(detail(pos) - 1, x(pos) * 2 + (index & 1), z(pos) * 2 + ((index & 2) >> 1))
}

/// `getDetailLevelWidthInBlocks`.
pub fn block_width(pos: i64) -> i32 {
    1 << detail(pos)
}

fn center(pos: i64, coordinate: i32) -> i32 {
    let detail = detail(pos);
    if detail == 0 {
        return coordinate;
    }
    let offset = if detail == 1 { 0 } else { 1 << (detail - 1) };
    coordinate * (1 << detail) + offset
}

pub fn center_x(pos: i64) -> i32 {
    center(pos, x(pos))
}

pub fn center_z(pos: i64) -> i32 {
    center(pos, z(pos))
}

/// `getMinCornerBlockX`.
pub fn min_block_x(pos: i64) -> i32 {
    let half = if detail(pos) != 1 { block_width(pos) / 2 } else { 0 };
    center_x(pos) - half
}

pub fn min_block_z(pos: i64) -> i32 {
    let half = if detail(pos) != 1 { block_width(pos) / 2 } else { 0 };
    center_z(pos) - half
}

/// `getChebyshevSignedBlockDistance`.
pub fn chebyshev_distance(pos: i64, block_x: i32, block_z: i32) -> i32 {
    (center_x(pos) - block_x).abs().max((center_z(pos) - block_z).abs()) - block_width(pos) / 2
}

/// `DhSectionPos.toString`.
pub fn describe(pos: i64) -> String {
    format!("{{{}*{},{}}}", detail(pos), x(pos), z(pos))
}

/// `FullDataPointUtil`: id (31 bits used), height 12, relative bottom Y 12, sky light 4, block light 4.
pub mod point {
    const HEIGHT_OFFSET: u32 = 32;
    const MIN_Y_OFFSET: u32 = 44;
    const SKY_LIGHT_OFFSET: u32 = 56;
    const BLOCK_LIGHT_OFFSET: u32 = 60;
    const ID_MASK: i64 = i32::MAX as i64;
    pub const EMPTY: i64 = 0;

    /// `encode` as a release build runs it: each field masked to its width, nothing checked.
    pub fn encode(id: i32, height: i32, min_y: i32, block_light: u8, sky_light: u8) -> i64 {
        (i64::from(id) & ID_MASK)
            | (i64::from(height & 0xfff) << HEIGHT_OFFSET)
            | (i64::from(min_y & 0xfff) << MIN_Y_OFFSET)
            | (i64::from(sky_light) << SKY_LIGHT_OFFSET)
            | (i64::from(block_light) << BLOCK_LIGHT_OFFSET)
    }

    pub fn id(point: i64) -> i32 {
        (point & ID_MASK) as i32
    }

    pub fn height(point: i64) -> i32 {
        ((point >> HEIGHT_OFFSET) & 0xfff) as i32
    }

    pub fn bottom_y(point: i64) -> i32 {
        ((point >> MIN_Y_OFFSET) & 0xfff) as i32
    }

    pub fn sky_light(point: i64) -> u8 {
        ((point >> SKY_LIGHT_OFFSET) & 0xf) as u8
    }

    pub fn block_light(point: i64) -> u8 {
        ((point >> BLOCK_LIGHT_OFFSET) & 0xf) as u8
    }

    pub fn set_id(point: i64, id: i32) -> i64 {
        (point & !ID_MASK) | (i64::from(id) & ID_MASK)
    }

    pub fn set_height(point: i64, height: i32) -> i64 {
        (point & !(0xfff << HEIGHT_OFFSET)) | (i64::from(height) << HEIGHT_OFFSET)
    }

    pub fn set_bottom_y(point: i64, bottom_y: i32) -> i64 {
        (point & !(0xfff << MIN_Y_OFFSET)) | (i64::from(bottom_y) << MIN_Y_OFFSET)
    }

    /// `remap`: the id replaced by its entry in `new_by_old`.
    pub fn remap(new_by_old: &[i32], point: i64) -> i64 {
        let id = id(point);
        set_id(point, new_by_old.get(id as usize).copied().unwrap_or(id))
    }

    pub fn set_block_light(point: i64, light: u8) -> i64 {
        (point & !(0xf << BLOCK_LIGHT_OFFSET)) | (i64::from(light) << BLOCK_LIGHT_OFFSET)
    }

    pub fn set_sky_light(point: i64, light: u8) -> i64 {
        (point & !(0xf << SKY_LIGHT_OFFSET)) | (i64::from(light) << SKY_LIGHT_OFFSET)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_round_trip() {
        let pos = encode(6, -3, 5);
        assert_eq!((detail(pos), x(pos), z(pos)), (6, -3, 5));
        assert_eq!(of_chunk(-1, 4), encode(6, -1, 1));
        assert_eq!(parent(encode(6, -3, 5)), encode(7, -2, 2));
        assert_eq!(child(encode(7, -2, 2), 3), encode(6, -3, 5));
        assert_eq!(min_block_x(encode(6, -1, 0)), -64);
    }

    #[test]
    fn points_round_trip() {
        let point = point::encode(5, 3, 70, 15, 9);
        assert_eq!((point::id(point), point::height(point), point::bottom_y(point), point::block_light(point), point::sky_light(point)), (5, 3, 70, 15, 9));
    }
}
