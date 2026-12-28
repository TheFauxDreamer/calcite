//! BCLib's `SplineHelper`: lines of points, in blocks from the feature's position.

use calcite_data::BlockState;
use calcite_java::mth;
use calcite_math::pow;
use calcite_random::RandomSource;

use super::fill::SILENT;
use super::maths::{Vec3, block_at, block_pos, float_cos, float_sin, floor, lerp, max};
use super::sdf::{Block, Sdf};
use super::zone::Zone;
use crate::feature::blocks::below;
use crate::feature::level::{FeatureLevel, LevelReader};

pub type Spline = Vec<Vec3>;

const TEST_FROM: f32 = 10.0;
const TEST_STEP: f32 = 3.0;

pub fn make([x1, y1, z1]: Vec3, [x2, y2, z2]: Vec3, points: i32) -> Spline {
    let count = points - 1;
    let mut spline = vec![[x1, y1, z1]];
    for at in 1..count {
        let delta = at as f32 / count as f32;
        spline.push([lerp(delta, x1, x2), lerp(delta, y1, y2), lerp(delta, z1, z2)]);
    }
    spline.push([x2, y2, z2]);
    spline
}

pub fn last(spline: &[Vec3]) -> Vec3 {
    *spline.last().expect("a spline has points")
}

pub fn smooth(spline: &[Vec3], segment_points: i32) -> Spline {
    let mut result = Vec::new();
    for pair in spline.windows(2) {
        for at in 0..segment_points {
            let delta = at as f32 / segment_points as f32;
            let delta = 0.5 - 0.5 * mth::cos(f64::from(delta * 3.14159_f32));
            result.push(std::array::from_fn(|axis| lerp(delta, pair[0][axis], pair[1][axis])));
        }
    }
    result.push(last(spline));
    result
}

/// `fitSpline`: cut off where it leaves the zone.
pub fn fit(spline: Spline, origin: [i32; 3], zone: Zone, radius: f32) -> Spline {
    if zone.is_unbounded() || spline.is_empty() {
        return spline;
    }
    let mut result = vec![spline[0]];
    for pair in spline.windows(2) {
        let (start, end) = (pair[0], pair[1]);
        let fitted = zone.fit_segment(start, end, origin, radius);
        if fitted.map(f32::to_bits) != end.map(f32::to_bits) {
            let [dx, dy, dz]: Vec3 = std::array::from_fn(|axis| fitted[axis] - start[axis]);
            if dx * dx + dy * dy + dz * dz > 1.0e-4 {
                result.push(fitted);
            }
            break;
        }
        result.push(fitted);
    }
    result
}

pub fn offset_parts(spline: &mut [Vec3], random: &mut impl RandomSource, amount: Vec3) {
    for point in spline.iter_mut().skip(1) {
        for axis in 0..3 {
            point[axis] += random.next_gaussian() as f32 * amount[axis];
        }
    }
}

pub fn power_offset(spline: &mut [Vec3], distance: f32, power: f32) {
    let longest = (spline.len() + 1) as f32;
    for (at, point) in spline.iter_mut().enumerate().skip(1) {
        let part = at as f32 / longest;
        point[1] += pow(f64::from(part), f64::from(power)) as f32 * distance;
    }
}

/// `buildSDF` with a radius for each part of the way.
pub fn shape_by<'a>(spline: &[Vec3], radius: impl Fn(f32) -> f32, block: impl Into<Block<'a>>) -> Sdf<'a> {
    let block = block.into();
    let parts = spline.len() as i32 - 2;
    let mut lines = spline.windows(2).enumerate().map(|(at, pair)| {
        // Written out, because rustc 1.100 takes the 0 / 0 of a spline of two points for 0 when it optimizes.
        let delta = if parts == 0 { f32::NAN } else { at as f32 / parts as f32 };
        Sdf::line(radius(delta), pair[0], pair[1], block.clone())
    });
    let first = lines.next().expect("a spline has two points");
    lines.fold(first, Sdf::union)
}

pub fn shape<'a>(spline: &[Vec3], from: f32, to: f32, block: impl Into<Block<'a>>) -> Sdf<'a> {
    shape_by(spline, |delta| lerp(delta, from, to), block)
}

/// The steps of a line, its last point included.
struct Steps {
    points: Vec<[i32; 3]>,
    down: bool,
}

pub fn line_steps(start: Vec3, end: Vec3, origin: [i32; 3]) -> (Vec<[i32; 3]>, Vec3) {
    let step: Vec3 = std::array::from_fn(|axis| end[axis] - start[axis]);
    let longest = max(step[0].abs(), max(step[1].abs(), step[2].abs()));
    let count = floor(f64::from(longest + 1.0));
    let step = step.map(|axis| axis / longest);
    let mut at = start;
    let mut points = Vec::new();
    for _ in 0..count {
        points.push(block_at(origin, at));
        at = std::array::from_fn(|axis| at[axis] + step[axis]);
    }
    points.push(block_at(origin, end));
    (points, step)
}

fn steps(start: Vec3, end: Vec3, origin: [i32; 3]) -> Steps {
    let (points, step) = line_steps(start, end, origin);
    Steps { points, down: f64::from(step[1].abs()) > 0.2 }
}

/// `fillSpline`, which stops at the first block in its way.
pub fn fill<L: FeatureLevel>(
    spline: &[Vec3],
    level: &mut L,
    random: &mut L::Random,
    state: BlockState,
    origin: [i32; 3],
    replace: impl Fn(BlockState) -> bool,
    zone: Option<Zone>,
) -> bool {
    spline.windows(2).all(|pair| {
        let Steps { points, down } = steps(pair[0], pair[1], origin);
        points.into_iter().filter(|&point| zone.is_none_or(|zone| zone.contains(point))).all(|point| {
            let there = level.block(point);
            if there != state && !replace(there) {
                return false;
            }
            level.set_block(random, point, state, SILENT);
            let under = level.block(below(point));
            if down && under == state || replace(under) {
                level.set_block(random, below(point), state, SILENT);
            }
            true
        })
    })
}

/// `fillSplineForce`, which goes on past what is in its way.
pub fn fill_force<L: FeatureLevel>(
    spline: &[Vec3],
    level: &mut L,
    random: &mut L::Random,
    state: BlockState,
    origin: [i32; 3],
    replace: impl Fn(BlockState) -> bool,
    zone: Option<Zone>,
) {
    for pair in spline.windows(2) {
        let Steps { points, down } = steps(pair[0], pair[1], origin);
        for point in points {
            if zone.is_some_and(|zone| !zone.contains(point)) || !replace(level.block(point)) {
                continue;
            }
            level.set_block(random, point, state, SILENT);
            if down && replace(level.block(below(point))) {
                level.set_block(random, below(point), state, SILENT);
            }
        }
    }
}

/// `canGenerate`: whether the way up is free, from ten blocks above the start.
pub fn can_generate<L: LevelReader>(spline: &[Vec3], scale: f32, start: [i32; 3], level: &L, replace: impl Fn(BlockState) -> bool, zone: Zone) -> bool {
    let place = |point: Vec3| -> Vec3 { std::array::from_fn(|axis| start[axis] as f32 + point[axis] * scale) };
    for pair in spline.windows(2) {
        let ([x1, y1, z1], [x2, y2, z2]) = (place(pair[0]), place(pair[1]));
        let mut y = y1;
        while y < y2 {
            if y - start[1] as f32 >= TEST_FROM {
                let delta = (y - y1) / (y2 - y1);
                let at = block_pos([lerp(delta, x1, x2), y, lerp(delta, z1, z2)].map(f64::from));
                if zone.contains(at) && !replace(level.block(at)) {
                    return false;
                }
            }
            y += TEST_STEP;
        }
    }
    true
}

/// `getPos`: the point part of the way between two points.
pub fn point(spline: &[Vec3], index: f32) -> Vec3 {
    let at = index as usize;
    if at >= spline.len() - 1 {
        return last(spline);
    }
    let delta = index - at as f32;
    std::array::from_fn(|axis| lerp(delta, spline[at][axis], spline[at + 1][axis]))
}

pub fn rotate(spline: &mut [Vec3], angle: f32) {
    let (sin, cos) = (float_sin(angle), float_cos(angle));
    for [x, _, z] in spline {
        (*x, *z) = (*x * cos + *z * sin, *x * sin + *z * cos);
    }
}

pub fn scale(spline: &mut [Vec3], x: f32, y: f32, z: f32) {
    for point in spline {
        *point = [point[0] * x, point[1] * y, point[2] * z];
    }
}

pub fn offset(spline: &mut [Vec3], [x, y, z]: Vec3) {
    for point in spline {
        *point = [x + point[0], y + point[1], z + point[2]];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As in Java, where 0 / 0 leaves the only line of a short spline without a radius, and the shape without a block.
    #[test]
    fn a_spline_of_one_line_has_no_shape() {
        let spline = make([0.0; 3], [0.0, 11.0, 0.0], std::hint::black_box(2));
        let shape = shape(&spline, 2.1, 1.5, BlockState::AIR);
        assert!(shape.distance([1.0, 0.0, 0.0], &mut calcite_random::LegacyRandom::new(0)).is_nan());
    }
}
