use crate::mth::floor;

const COLUMNS: usize = 256;
const WORD_BITS: usize = 64;

pub struct CarvingMask {
    min_y: i32,
    max_y: i32,
    height: usize,
    words: Vec<u64>,
    squares: Vec<f64>,
}

struct Reach {
    corner: [i32; 2],
    x: [i32; 2],
    above_y: i32,
    max_y: i32,
    z: [i32; 2],
}

impl Reach {
    fn of(chunk: [i32; 2], [x, y, z]: [f64; 3], [horizontal_radius, vertical_radius]: [f64; 2], mask: &CarvingMask) -> Option<Reach> {
        let corner = [chunk[0] << 4, chunk[1] << 4];
        let center = [f64::from(corner[0] + 8), f64::from(corner[1] + 8)];
        let max_delta = 16.0 + horizontal_radius * 2.0;
        if (x - center[0]).abs() > max_delta || (z - center[1]).abs() > max_delta {
            return None;
        }
        let across = |center: f64, corner: i32| [(floor(center - horizontal_radius) - corner - 1).max(0), (floor(center + horizontal_radius) - corner).min(15)];
        Some(Reach {
            corner,
            x: across(x, corner[0]),
            above_y: (floor(y - vertical_radius) - 1).max(mask.min_y),
            max_y: (floor(y + vertical_radius) + 1).min(mask.max_y),
            z: across(z, corner[1]),
        })
    }
}

fn away(block: i32, center: f64, radius: f64) -> f64 {
    (f64::from(block) + 0.5 - center) / radius
}

impl CarvingMask {
    pub fn new(min_y: i32, max_y: i32) -> CarvingMask {
        let height = (max_y - min_y + 1).max(0) as usize;
        CarvingMask {
            min_y,
            max_y,
            height,
            words: vec![0; (COLUMNS * height).div_ceil(WORD_BITS)],
            squares: Vec::new(),
        }
    }

    pub fn min_y(&self) -> i32 {
        self.min_y
    }

    pub fn max_y(&self) -> i32 {
        self.max_y
    }

    pub fn carve(&mut self, x: i32, y: i32, z: i32) {
        let index = (y - self.min_y) as usize + (z + (x << 4)) as usize * self.height;
        self.words[index / WORD_BITS] |= 1 << (index % WORD_BITS);
    }

    fn carve_run(&mut self, x: i32, z: i32, [low, high]: [i32; 2]) {
        let column = (z + (x << 4)) as usize * self.height;
        let (first, last) = (column + (low - self.min_y) as usize, column + (high - self.min_y) as usize);
        for word in first / WORD_BITS..=last / WORD_BITS {
            let mut run = u64::MAX;
            if word == first / WORD_BITS {
                run &= u64::MAX << (first % WORD_BITS);
            }
            if word == last / WORD_BITS {
                run &= u64::MAX >> (WORD_BITS - 1 - last % WORD_BITS);
            }
            self.words[word] |= run;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.words.iter().all(|&word| word == 0)
    }

    fn is_set(&self, index: usize) -> bool {
        self.words[index / WORD_BITS] >> (index % WORD_BITS) & 1 != 0
    }

    pub fn apply_filter(&mut self, test: impl Fn(i32, i32, i32) -> bool) {
        if self.is_empty() {
            return;
        }
        let mut index = 0;
        for x in 0..16 {
            for z in 0..16 {
                for y in 0..self.height {
                    if self.is_set(index) && !test(x, y as i32 + self.min_y, z) {
                        self.words[index / WORD_BITS] &= !(1 << (index % WORD_BITS));
                    }
                    index += 1;
                }
            }
        }
    }

    #[inline]
    pub fn is_carved(&self, x: i32, y: i32, z: i32) -> bool {
        let offset = y - self.min_y;
        offset >= 0 && (offset as usize) < self.height && self.is_set(offset as usize + (z + (x << 4)) as usize * self.height)
    }

    #[inline]
    pub fn highest_carved_in(&self, x: i32, z: i32, y_low: i32, y_high: i32) -> Option<i32> {
        let lo = y_low.max(self.min_y);
        let hi = y_high.min(self.max_y);
        if lo > hi {
            return None;
        }
        let col_base = (z + (x << 4)) as usize * self.height;
        let bit_lo = col_base + (lo - self.min_y) as usize;
        let bit_hi = col_base + (hi - self.min_y) as usize;
        let w_lo = bit_lo >> 6;
        let w_hi = bit_hi >> 6;
        for w in (w_lo..=w_hi).rev() {
            let mut word = self.words[w];
            if w == w_hi {
                word &= u64::MAX >> (63 - (bit_hi & 63));
            }
            if w == w_lo {
                word &= u64::MAX << (bit_lo & 63);
            }
            if word != 0 {
                let bit = (w << 6) + (63 - word.leading_zeros() as usize);
                return Some(self.min_y + (bit - col_base) as i32);
            }
        }
        None
    }
}

pub fn carve_cave(chunk: [i32; 2], center: [f64; 3], radii: [f64; 2], floor_level: f64, mask: &mut CarvingMask) {
    let [horizontal_radius, vertical_radius] = radii;
    if vertical_radius <= 0.0 || vertical_radius.is_nan() {
        return carve_ellipsoid(chunk, center, radii, mask, |xd, yd, zd, _| is_outside_cave([xd, yd, zd], floor_level));
    }
    let Some(reach) = Reach::of(chunk, center, radii, mask) else {
        return;
    };
    let [x, y, z] = center;
    let mut squares = std::mem::take(&mut mask.squares);
    squares.clear();
    for world_y in reach.above_y + 1..=reach.max_y {
        let yd = (f64::from(world_y) - 0.5 - y) / vertical_radius;
        if yd <= floor_level {
            continue;
        }
        squares.push(yd * yd);
    }
    let lowest = reach.max_y + 1 - squares.len() as i32;
    let across_z: [f64; 16] = std::array::from_fn(|z_index| {
        let zd = away(reach.corner[1] + z_index as i32, z, horizontal_radius);
        zd * zd
    });
    for x_index in reach.x[0]..=reach.x[1] {
        let xd = away(reach.corner[0] + x_index, x, horizontal_radius);
        let across_x = xd * xd;
        for z_index in reach.z[0]..=reach.z[1] {
            let across_z = across_z[z_index as usize];
            if across_x + across_z >= 1.0 {
                continue;
            }
            let is_outside = |&square: &f64| across_x + square + across_z >= 1.0;
            let Some(bottom) = squares.iter().position(|square| !is_outside(square)) else {
                continue;
            };
            let above = squares.iter().rev().take_while(|&square| is_outside(square)).count();
            mask.carve_run(x_index, z_index, [lowest + bottom as i32, reach.max_y - above as i32]);
        }
    }
    mask.squares = squares;
}

fn is_outside_cave([xd, yd, zd]: [f64; 3], floor_level: f64) -> bool {
    yd <= floor_level || xd * xd + yd * yd + zd * zd >= 1.0
}

pub fn carve_ellipsoid(chunk: [i32; 2], center: [f64; 3], radii: [f64; 2], mask: &mut CarvingMask, mut skip: impl FnMut(f64, f64, f64, i32) -> bool) {
    let Some(reach) = Reach::of(chunk, center, radii, mask) else {
        return;
    };
    let [x, y, z] = center;
    let [horizontal_radius, vertical_radius] = radii;
    for x_index in reach.x[0]..=reach.x[1] {
        let xd = away(reach.corner[0] + x_index, x, horizontal_radius);
        for z_index in reach.z[0]..=reach.z[1] {
            let zd = away(reach.corner[1] + z_index, z, horizontal_radius);
            if xd * xd + zd * zd >= 1.0 {
                continue;
            }
            for world_y in (reach.above_y + 1..=reach.max_y).rev() {
                let yd = (f64::from(world_y) - 0.5 - y) / vertical_radius;
                if !skip(xd, yd, zd, world_y) {
                    mask.carve(x_index, world_y, z_index);
                }
            }
        }
    }
}

pub fn can_reach(chunk: [i32; 2], x: f64, z: f64, step: i32, total_steps: i32, thickness: f32) -> bool {
    let middle = [f64::from((chunk[0] << 4) + 8), f64::from((chunk[1] << 4) + 8)];
    let xd = x - middle[0];
    let zd = z - middle[1];
    let remaining = f64::from(total_steps - step);
    let reach = f64::from(thickness + 2.0 + 16.0);
    xd * xd + zd * zd - remaining * remaining <= reach * reach
}

#[cfg(test)]
mod tests {
    use calcite_random::{LegacyRandom, RandomSource};

    use super::*;

    #[test]
    fn a_cave_carves_the_blocks_of_its_ellipsoid() {
        let mut random = LegacyRandom::new(31);
        for _ in 0..2_000 {
            let chunk = [random.next_int_bounded(9) - 4, random.next_int_bounded(9) - 4];
            let center = [
                f64::from(chunk[0] << 4) + random.next_double() * 40.0 - 12.0,
                random.next_double() * 420.0 - 80.0,
                f64::from(chunk[1] << 4) + random.next_double() * 40.0 - 12.0,
            ];
            let radii = [random.next_double() * 12.0, random.next_double() * 14.0];
            let floor_level = random.next_double() * 1.4 - 1.2;
            let (mut runs, mut blocks) = (CarvingMask::new(-63, 312), CarvingMask::new(-63, 312));
            carve_cave(chunk, center, radii, floor_level, &mut runs);
            carve_ellipsoid(chunk, center, radii, &mut blocks, |xd, yd, zd, _| is_outside_cave([xd, yd, zd], floor_level));
            assert!(runs.words == blocks.words, "{chunk:?} {center:?} {radii:?} {floor_level}");
        }
    }
}
