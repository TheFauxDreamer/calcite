//! `/chunky debug map` (`GenerationMap`): one pixel per chunk of the selection, or per square of chunks once the
//! selection is wider than 4096, coloured by what the region files say of it, and saved as a paletted PNG.

use std::io::Write;
use std::path::Path;

use crate::region::{self, Slot};
use crate::selection::Selection;
use crate::shape::Shape;

pub const FULL: usize = 0;
pub const UNFINISHED: usize = 1;
pub const MISSING: usize = 2;
pub const INCOMPLETE: usize = 3;
pub const INVALID: usize = 4;
/// Pixels outside the shape: transparent white.
const OUTSIDE: u8 = 5;
const COLORS: [u32; 6] = [0x7f_b238, 0x4f_8fe0, 0x00_0000, 0xe5_e533, 0xe0_3c3c, 0xff_ffff];
const MAX_SIZE: i32 = 4096;

/// What a map found, for `format_debug_map`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Counts {
    pub counts: [i64; 5],
    /// Whether each pixel is one chunk, so the missing count is exact.
    pub exact: bool,
}

pub struct GenerationMap {
    shape: Shape,
    min_chunk_x: i32,
    min_chunk_z: i32,
    chunks_x: i32,
    chunks_z: i32,
    scale: i32,
    width: i32,
    height: i32,
    pixels: Vec<u8>,
    /// Chunks found per pixel, once a pixel covers more than one.
    present: Option<Vec<i32>>,
    counts: [i64; 5],
}

fn ceil_div(value: i32, divisor: i32) -> i32 {
    value.div_euclid(divisor) + i32::from(value.rem_euclid(divisor) != 0)
}

impl GenerationMap {
    pub fn new(selection: &Selection) -> GenerationMap {
        let (chunks_x, chunks_z) = (2 * selection.radius_chunks_x() + 1, 2 * selection.radius_chunks_z() + 1);
        let scale = ceil_div(chunks_x.max(chunks_z), MAX_SIZE);
        let (width, height) = (ceil_div(chunks_x, scale), ceil_div(chunks_z, scale));
        let size = (width as usize) * (height as usize);
        GenerationMap {
            shape: Shape::of(selection, true),
            min_chunk_x: selection.center_chunk_x() - selection.radius_chunks_x(),
            min_chunk_z: selection.center_chunk_z() - selection.radius_chunks_z(),
            chunks_x,
            chunks_z,
            scale,
            width,
            height,
            pixels: vec![if scale == 1 { MISSING as u8 } else { 0 }; size],
            present: (scale != 1).then(|| vec![0; size]),
            counts: [0; 5],
        }
    }

    /// `scan`: reads the region files that overlap the selection, a quarter of the processors at a time.
    pub fn scan(&mut self, region_dir: Option<&Path>) -> std::io::Result<()> {
        if let Some(dir) = region_dir.filter(|dir| dir.is_dir()) {
            let (min_rx, min_rz) = (self.min_chunk_x >> 5, self.min_chunk_z >> 5);
            let (max_rx, max_rz) = ((self.min_chunk_x + self.chunks_x - 1) >> 5, (self.min_chunk_z + self.chunks_z - 1) >> 5);
            let mut regions = Vec::new();
            for entry in std::fs::read_dir(dir)? {
                let path = entry?.path();
                let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                if let Some((rx, rz)) = region::region_of_file(&name).filter(|&(rx, rz)| rx >= min_rx && rx <= max_rx && rz >= min_rz && rz <= max_rz) {
                    regions.push((path, rx, rz));
                }
            }
            let threads = std::thread::available_parallelism().map_or(1, |count| (count.get() / 4).max(1));
            let found = std::sync::Mutex::new(Vec::new());
            let next = std::sync::atomic::AtomicUsize::new(0);
            std::thread::scope(|scope| {
                for _ in 0..threads {
                    scope.spawn(|| {
                        while let Some((path, rx, rz)) = regions.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                            let statuses = scan_region(path, *rx, *rz);
                            found.lock().expect("no region scan panicked").push((*rx << 5, *rz << 5, statuses));
                        }
                    });
                }
            });
            for (chunk_x, chunk_z, statuses) in found.into_inner().expect("no region scan panicked") {
                self.record(chunk_x, chunk_z, &statuses);
            }
        }
        self.count_missing();
        Ok(())
    }

    fn record(&mut self, region_chunk_x: i32, region_chunk_z: i32, statuses: &[usize; 1024]) {
        for (index, &status) in statuses.iter().enumerate() {
            if status == MISSING {
                continue;
            }
            let (x, z) = (region_chunk_x + (index & 31) as i32, region_chunk_z + (index >> 5) as i32);
            let (offset_x, offset_z) = (x - self.min_chunk_x, z - self.min_chunk_z);
            if offset_x < 0 || offset_z < 0 || offset_x >= self.chunks_x || offset_z >= self.chunks_z {
                continue;
            }
            if self.shape.is_bounding(f64::from((x << 4) + 8), f64::from((z << 4) + 8)) {
                self.counts[status] += 1;
            }
            let pixel = (offset_z / self.scale * self.width + offset_x / self.scale) as usize;
            match &mut self.present {
                None => self.pixels[pixel] = status as u8,
                Some(present) => {
                    self.pixels[pixel] = self.pixels[pixel].max(status as u8);
                    present[pixel] += 1;
                }
            }
        }
    }

    fn count_missing(&mut self) {
        for pixel_z in 0..self.height {
            let covered_z = self.scale.min(self.chunks_z - pixel_z * self.scale);
            for pixel_x in 0..self.width {
                let pixel = (pixel_z * self.width + pixel_x) as usize;
                let covered_x = self.scale.min(self.chunks_x - pixel_x * self.scale);
                let missing = match &self.present {
                    None => i32::from(self.pixels[pixel] == MISSING as u8),
                    Some(present) => covered_x * covered_z - present[pixel],
                };
                if missing > 0 {
                    self.pixels[pixel] = self.pixels[pixel].max(MISSING as u8);
                    if self.is_inside(pixel_x, pixel_z) {
                        self.counts[MISSING] += i64::from(missing);
                    }
                }
            }
        }
    }

    fn is_inside(&self, pixel_x: i32, pixel_z: i32) -> bool {
        let chunk_x = self.min_chunk_x + pixel_x * self.scale + self.scale.min(self.chunks_x - pixel_x * self.scale) / 2;
        let chunk_z = self.min_chunk_z + pixel_z * self.scale + self.scale.min(self.chunks_z - pixel_z * self.scale) / 2;
        self.shape.is_bounding(f64::from((chunk_x << 4) + 8), f64::from((chunk_z << 4) + 8))
    }

    pub fn counts(&self) -> Counts {
        Counts { counts: self.counts, exact: self.scale == 1 }
    }

    /// `write`: a 4-bit paletted PNG of the six colours, the last transparent, as `ImageIO` writes the image.
    pub fn write(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = std::path::absolute(path)?.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let row_bytes = (self.width as usize).div_ceil(2);
        let mut raw = Vec::with_capacity((row_bytes + 1) * self.height as usize);
        for pixel_z in 0..self.height {
            raw.push(0);
            let start = raw.len();
            raw.resize(start + row_bytes, 0);
            for pixel_x in 0..self.width {
                let sample = if self.is_inside(pixel_x, pixel_z) { self.pixels[(pixel_z * self.width + pixel_x) as usize] } else { OUTSIDE };
                raw[start + pixel_x as usize / 2] |= if pixel_x % 2 == 0 { sample << 4 } else { sample };
            }
        }
        let mut header = Vec::with_capacity(13);
        header.extend_from_slice(&(self.width as u32).to_be_bytes());
        header.extend_from_slice(&(self.height as u32).to_be_bytes());
        header.extend_from_slice(&[4, 3, 0, 0, 0]);
        let palette: Vec<u8> = COLORS.iter().flat_map(|color| [(color >> 16) as u8, (color >> 8) as u8, *color as u8]).collect();
        let alpha = [0xff, 0xff, 0xff, 0xff, 0xff, 0x00];
        let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(&raw)?;
        let data = encoder.finish()?;
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        for (kind, body) in [(b"IHDR", &header[..]), (b"PLTE", &palette[..]), (b"tRNS", &alpha[..]), (b"IDAT", &data[..]), (b"IEND", &[][..])] {
            png.extend_from_slice(&(body.len() as u32).to_be_bytes());
            let start = png.len();
            png.extend_from_slice(kind);
            png.extend_from_slice(body);
            let crc = crc32fast::hash(&png[start..]);
            png.extend_from_slice(&crc.to_be_bytes());
        }
        std::fs::write(path, png)
    }
}

/// `scanRegion`: each chunk's status, by its index in the region.
fn scan_region(path: &Path, region_x: i32, region_z: i32) -> [usize; 1024] {
    let mut statuses = [MISSING; 1024];
    for (index, slot) in region::slots(path).into_iter().enumerate() {
        let (x, z) = ((region_x << 5) + (index & 31) as i32, (region_z << 5) + (index >> 5) as i32);
        statuses[index] = match slot {
            Slot::Missing => MISSING,
            Slot::Invalid => INVALID,
            Slot::Data(data) if !region::is_valid(&data, x, z) => INVALID,
            Slot::Data(data) if !region::is_full_status_of(&data) => INCOMPLETE,
            Slot::Data(data) if region::is_full(&data) => FULL,
            Slot::Data(_) => UNFINISHED,
        };
    }
    statuses
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_world_without_regions_is_all_missing() {
        let mut selection = Selection::new("minecraft:overworld");
        selection.radius_x = 40.0;
        selection.radius_z = 40.0;
        let mut map = GenerationMap::new(&selection);
        map.scan(None).expect("nothing to read");
        let counts = map.counts();
        assert!(counts.exact);
        assert_eq!(counts.counts, [0, 0, 49, 0, 0]);
    }

    #[test]
    fn wide_selections_share_pixels() {
        let mut selection = Selection::new("minecraft:overworld");
        selection.radius_x = 33_000.0;
        selection.radius_z = 33_000.0;
        let map = GenerationMap::new(&selection);
        assert_eq!((map.scale, map.width, map.height), (2, 2064, 2064));
    }
}
