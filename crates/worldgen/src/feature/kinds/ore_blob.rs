use calcite_java::mth::{floor, sin as table_sin};
use calcite_random::RandomSource;
use fearless_simd::prelude::*;
use fearless_simd::{Level, dispatch, f64x4};

const PI: f32 = std::f64::consts::PI as f32;
const LANES: usize = 4;
const GONE: f64 = -1.0;
const INSIDE_BLOCK: f64 = 1.0 - 1e-6;
const UNTOUCHED: Reach = Reach { lowest: [f64::INFINITY; LANES], highest: [f64::NEG_INFINITY; LANES] };

pub struct Frame {
    pub start: [i32; 2],
    pub size: i32,
    pub heights: [i32; 2],
}

#[derive(Clone, Copy)]
struct Reach {
    lowest: [f64; LANES],
    highest: [f64; LANES],
}

#[derive(Default)]
pub struct Blob {
    centers: Vec<[f64; 3]>,
    radii: Vec<f64>,
    gaps: Vec<f64>,
    middles: Vec<[f64; LANES]>,
    columns: Vec<Reach>,
    row: usize,
    from: [i32; 2],
    to: [i32; 2],
}

impl Blob {
    pub fn carve(&mut self, spheres: i32, ends: [[f64; 2]; 3], frame: &Frame, random: &mut impl RandomSource) {
        self.scatter(spheres, ends, random);
        self.row = (frame.size as usize).div_ceil(LANES);
        self.columns.clear();
        self.columns.resize(self.row * frame.size as usize, UNTOUCHED);
        self.middles.clear();
        self.middles.extend((0..self.row as i32).map(|group| std::array::from_fn(|lane| f64::from(frame.start[1] + group * LANES as i32 + lane as i32) + 0.5)));
        self.from = [frame.size; 2];
        self.to = [-1; 2];
        let level = Level::new();
        dispatch!(level, simd => {
            drop_covered(simd, &mut self.radii, &self.gaps);
            self.sweep(simd, frame);
        });
    }

    pub fn columns_x(&self) -> std::ops::RangeInclusive<i32> {
        self.from[0]..=self.to[0]
    }

    pub fn columns_z(&self) -> std::ops::RangeInclusive<i32> {
        self.from[1]..=self.to[1]
    }

    pub fn heights(&self, x: i32, z: i32) -> Option<[i32; 2]> {
        let reach = &self.columns[x as usize * self.row + z as usize / LANES];
        let lowest = reach.lowest[z as usize % LANES];
        (lowest < f64::INFINITY).then(|| [lowest as i32, reach.highest[z as usize % LANES] as i32])
    }

    fn scatter(&mut self, spheres: i32, ends: [[f64; 2]; 3], random: &mut impl RandomSource) {
        self.centers.clear();
        self.radii.clear();
        let mut largest = 0.0f64;
        for index in 0..spheres {
            let step = index as f32 / spheres as f32;
            let spread = random.next_double() * f64::from(spheres) / 16.0;
            let radius = (f64::from(table_sin(f64::from(PI * step)) + 1.0) * spread + 1.0) / 2.0;
            self.centers.push(ends.map(|[from, to]| from + f64::from(step) * (to - from)));
            self.radii.push(radius);
            largest = largest.max(radius);
        }
        self.radii.extend([0.0; LANES]);
        let [dx, dy, dz] = ends.map(|[from, to]| to - from);
        let step_distance = (dx * dx + dy * dy + dz * dz).sqrt() / f64::from(spheres);
        self.gaps.clear();
        self.gaps.extend((1..spheres).map(|steps| f64::from(steps) * step_distance).take_while(|&distance| distance <= largest).map(|distance| distance * distance));
        self.gaps.extend([f64::INFINITY; LANES]);
    }

    #[inline(always)]
    fn sweep<S: Simd>(&mut self, simd: S, frame: &Frame) {
        let [start_x, start_z] = frame.start;
        let last = frame.size - 1;
        let [lowest, highest] = frame.heights.map(|height| f64x4::splat(simd, f64::from(height)));
        let one = f64x4::splat(simd, 1.0);
        let zero = f64x4::splat(simd, 0.0);
        let never = f64x4::splat(simd, f64::INFINITY);
        let inside_block = f64x4::splat(simd, INSIDE_BLOCK);
        for (&[xx, yy, zz], &radius) in self.centers.iter().zip(&self.radii) {
            if radius < 0.0 {
                continue;
            }
            let radius_sq = radius * radius;
            let x_min = floor(xx - radius).max(start_x) - start_x;
            let z_min = floor(zz - radius).max(start_z) - start_z;
            let x_max = (floor(xx + radius) - start_x).clamp(x_min, last);
            let z_max = (floor(zz + radius) - start_z).clamp(z_min, last);
            self.from = [self.from[0].min(x_min), self.from[1].min(z_min)];
            self.to = [self.to[0].max(x_max), self.to[1].max(z_max)];
            let middle_y = f64x4::splat(simd, yy - 0.5);
            let middle_z = f64x4::splat(simd, zz);
            let groups = z_min as usize / LANES..z_max as usize / LANES + 1;
            for x in x_min..=x_max {
                let dx = f64::from(start_x + x) + 0.5 - xx;
                let after_x = radius_sq - dx * dx;
                if after_x <= 0.0 {
                    continue;
                }
                let after_x = f64x4::splat(simd, after_x);
                let row = &mut self.columns[x as usize * self.row..][..self.row];
                for (reach, middles) in row[groups.clone()].iter_mut().zip(&self.middles[groups.clone()]) {
                    let dz = f64x4::from_slice(simd, middles) - middle_z;
                    let remaining = after_x - dz * dz;
                    let lowest_yet = f64x4::from_slice(simd, &reach.lowest);
                    let highest_yet = f64x4::from_slice(simd, &reach.highest);
                    let room = (middle_y - lowest_yet).min(highest_yet - middle_y) + inside_block;
                    let within = remaining.simd_le(zero) | (room.simd_gt(zero) & remaining.simd_le(room * room));
                    if within.all_true() {
                        continue;
                    }
                    let half_span = remaining.sqrt();
                    let low = ((middle_y - half_span).floor() + one).max(lowest);
                    let high = ((middle_y + half_span).ceil() - one).min(highest);
                    let touched = remaining.simd_gt(zero) & low.simd_le(high);
                    touched.select(low, never).min(lowest_yet).store_slice(&mut reach.lowest);
                    touched.select(high, -never).max(highest_yet).store_slice(&mut reach.highest);
                }
            }
        }
    }
}

#[inline(always)]
fn drop_covered<S: Simd>(simd: S, radii: &mut [f64], gaps: &[f64]) {
    let spheres = radii.len() - LANES;
    let zero = f64x4::splat(simd, 0.0);
    for first in 0..spheres {
        let radius = radii[first];
        if radius <= 0.0 {
            continue;
        }
        let own = f64x4::splat(simd, radius);
        let reach = (gaps.len() - LANES).min(spheres - first - 1);
        'others: for ahead in (0..reach).step_by(LANES) {
            let gaps = &gaps[ahead..ahead + LANES];
            let others = &mut radii[first + 1 + ahead..][..LANES];
            let lanes = f64x4::from_slice(simd, others);
            let difference = own - lanes;
            let covering = lanes.simd_gt(zero) & (difference * difference).simd_gt(f64x4::from_slice(simd, gaps));
            if !covering.any_true() {
                continue;
            }
            for (other, &gap) in others.iter_mut().zip(gaps) {
                let difference = radius - *other;
                if *other <= 0.0 || difference * difference <= gap {
                    continue;
                }
                if difference <= 0.0 {
                    radii[first] = GONE;
                    break 'others;
                }
                *other = GONE;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use calcite_random::LegacyRandom;

    use super::*;

    fn by_block(spheres: i32, ends: [[f64; 2]; 3], frame: &Frame, random: &mut LegacyRandom) -> Vec<Option<[i32; 2]>> {
        let size = spheres as usize;
        let mut data: Vec<[f64; 4]> = Vec::new();
        let mut largest = 0.0f64;
        for index in 0..size {
            let step = index as f32 / spheres as f32;
            let spread = random.next_double() * f64::from(spheres) / 16.0;
            let radius = (f64::from(table_sin(f64::from(PI * step)) + 1.0) * spread + 1.0) / 2.0;
            let [x, y, z] = ends.map(|[from, to]| from + f64::from(step) * (to - from));
            data.push([x, y, z, radius]);
            largest = largest.max(radius);
        }
        let step_distance = ends.iter().map(|[from, to]| (to - from) * (to - from)).sum::<f64>().sqrt() / f64::from(spheres);
        for first in 0..size - 1 {
            if data[first][3] <= 0.0 {
                continue;
            }
            let radius = data[first][3];
            for second in first + 1..size {
                if data[second][3] <= 0.0 {
                    continue;
                }
                let distance = (second - first) as f64 * step_distance;
                let difference = radius - data[second][3];
                if difference * difference > distance * distance {
                    if difference <= 0.0 {
                        data[first][3] = -1.0;
                        break;
                    }
                    data[second][3] = -1.0;
                }
                if distance > largest {
                    break;
                }
            }
        }
        let mut columns = Vec::new();
        for x in frame.start[0]..frame.start[0] + frame.size {
            for z in frame.start[1]..frame.start[1] + frame.size {
                let mut reach: Option<[i32; 2]> = None;
                for &[xx, yy, zz, radius] in &data {
                    let (dx, dz) = (f64::from(x) + 0.5 - xx, f64::from(z) + 0.5 - zz);
                    let remaining = radius * radius - dx * dx - dz * dz;
                    if radius < 0.0 || remaining <= 0.0 {
                        continue;
                    }
                    let low = (floor(yy - 0.5 - remaining.sqrt()) + 1).max(frame.heights[0]);
                    let high = ((yy - 0.5 + remaining.sqrt()).ceil() as i32 - 1).min(frame.heights[1]);
                    if low <= high {
                        reach = Some(reach.map_or([low, high], |[lowest, highest]| [lowest.min(low), highest.max(high)]));
                    }
                }
                columns.push(reach);
            }
        }
        columns
    }

    #[test]
    fn carved_columns_match_a_block_by_block_search() {
        let mut layout = LegacyRandom::new(11);
        let mut blob = Blob::default();
        for round in 0..600 {
            let spheres = 1 + round % 64;
            let spread = f64::from(spheres) / 8.0;
            let angle = layout.next_double() * 3.0;
            let [x, y, z] = [layout.next_int_bounded(40_000) - 20_000, layout.next_int_bounded(90) - 70, layout.next_int_bounded(40_000) - 20_000];
            let (sin, cos) = angle.sin_cos();
            let ends = [
                [f64::from(x) + sin * spread, f64::from(x) - sin * spread],
                [f64::from(y + layout.next_int_bounded(3)), f64::from(y + layout.next_int_bounded(3))],
                [f64::from(z) + cos * spread, f64::from(z) - cos * spread],
            ];
            let reach = spread.ceil() as i32 + (spread as i32 + 2) / 2;
            let frame = Frame { start: [x - reach, z - reach], size: 2 * reach, heights: [-64, 10] };
            let seed = i64::from(round);
            let expected = by_block(spheres, ends, &frame, &mut LegacyRandom::new(seed));
            blob.carve(spheres, ends, &frame, &mut LegacyRandom::new(seed));
            for (index, expected) in expected.into_iter().enumerate() {
                let (x, z) = (index as i32 / frame.size, index as i32 % frame.size);
                let inside = blob.columns_x().contains(&x) && blob.columns_z().contains(&z);
                assert_eq!(if inside { blob.heights(x, z) } else { None }, expected, "round {round}, column {x} {z}");
            }
        }
    }
}
