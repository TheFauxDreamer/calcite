use calcite_data::BlockState;
use calcite_random::RandomSource;

use super::super::fill::Fill;
use super::super::ground::is_nylium;
use super::super::maths::{TAU, Vec3, between, float_between, float_cos, float_sin, floor, lerp};
use super::super::spline;
use super::super::zone::Zone;
use super::{Wood, set, stands_on, waterlog_submerged};
use crate::feature::blocks::{above, block, offset, with};
use crate::feature::level::FeatureLevel;
use crate::feature::traits::can_be_replaced;

const UP: Vec3 = [0.0, 1.0, 0.0];
const STRANDS: i32 = 10;

fn colored(leaves: BlockState, color: i32) -> BlockState {
    with(leaves, "color", &color.clamp(0, 7).to_string())
}

pub fn helix_tree<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3]) -> bool {
    if !stands_on(level, position, is_nylium) {
        return false;
    }
    set(level, random, position, BlockState::AIR);
    let wood = Wood::of("helix_tree");
    let angle = random.next_float() * TAU;
    let reach = float_between(4.5, 6.0, random);
    let scale = float_between(0.5, 1.0, random);
    let mut strand: Vec<Vec3> = (0..STRANDS)
        .map(|at| {
            let radius = (0.9 - at as f32 * 0.1) * reach;
            let turn = at as f32 + angle;
            [float_sin(turn) * radius, (at * 2) as f32, float_cos(turn) * radius]
        })
        .collect();
    let one = spline::shape(&strand, 1.7, 0.5, wood.bark);
    let both = one.clone().rotate(UP, std::f32::consts::PI).union(one);
    let top = spline::last(&strand);
    let mut stem = spline::make([0.0; 3], [0.0, 20.0, 0.0], 5);
    let middle = spline::shape(&stem, 1.0, 0.5, wood.bark).translate(top[0], top[1], top[2]);
    let shape = both.smooth_union(3.0, middle).scale(scale);
    let zone = Zone::of(level);
    let [x, y, z] = position;
    let (wide, down, up) = ((30.0 * scale) as i32, (-20.0 * scale) as i32, (100.0 * scale) as i32);
    let corner = |wide: i32, up: i32| zone.clamp([x + wide, y + up, z + wide]).map(|axis| f64::from(axis) + 0.5);
    Fill::<L::Random>::new(shape).post(wood.log_inside()).area(level, random, position, corner(-wide, down), corner(wide, up));
    spline::scale(&mut strand, scale, scale, scale);
    spline::fill_force(&strand, level, random, wood.bark, position, can_be_replaced, None);
    spline::rotate(&mut strand, std::f32::consts::PI);
    spline::fill_force(&strand, level, random, wood.bark, position, can_be_replaced, None);
    spline::scale(&mut stem, scale, scale, scale);
    // Better End holds on to the strand's last point, which has moved with it.
    let top = spline::last(&strand);
    let leaf_start = std::array::from_fn(|axis| position[axis] + (f64::from(top[axis]) + 0.5) as i32);
    spline::fill_force(&stem, level, random, wood.log, leaf_start, can_be_replaced, None);
    leaves(level, random, leaf_start, angle, scale);
    waterlog_submerged(level, random, position, 20);
    true
}

fn leaves<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3], angle: f32, scale: f32) {
    let leaves = block("betterend:helix_tree_leaves").default_state();
    let reach = float_between(8.0, 11.0, random);
    let count = between(20, 30, random);
    let step = 20.0 / count as f32 * scale * 1.75;
    let shrink = 20.0 / count as f32 * 0.05;
    let edge: Vec<Vec3> = (0..=count)
        .map(|at| {
            let radius = 1.0 - at as f32 * shrink;
            let radius = radius * radius * 2.0 - 1.0;
            let radius = (1.0 - radius * radius) * reach * scale;
            let turn = at as f32 * 0.45 + angle;
            [float_sin(turn) * radius, at as f32 * step, float_cos(turn) * radius]
        })
        .collect();
    for (at, pair) in edge.windows(2).enumerate() {
        let (from, to) = (pair[0], pair[1]);
        let color = (at as i32 + 1) / 2 - 1;
        let bottom = floor(f64::from(from[1])) as f32;
        let top = floor(f64::from(to[1])) as f32;
        let height = to[1] - from[1];
        let mut y = bottom;
        while y <= top {
            let delta = (y - bottom) / height;
            let [x, z] = [lerp(delta, from[0], to[0]), lerp(delta, from[2], to[2])];
            leaf_line(level, random, position, [0.0, y, 0.0], [x, y, z], leaves, color);
            let side = |value: f32| if value > 0.0 { 1.0 } else { -1.0 };
            let (start, end) = if x.abs() > z.abs() {
                ([0.0, y, side(0.0 + z.abs())], [x, y, side(z + z.abs())])
            } else {
                ([side(0.0 + x.abs()), y, 0.0], [side(x + x.abs()), y, z])
            };
            leaf_line(level, random, position, start, end, leaves, color);
            y += 0.2;
        }
    }
    let mut tip = offset(position, 0, spline::last(&edge)[1] as i32, 0);
    for _ in 0..3 {
        if !level.block(tip).is_air() {
            return;
        }
        set(level, random, tip, colored(leaves, 7));
        tip = above(tip);
    }
}

fn leaf_line<L: FeatureLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3], start: Vec3, end: Vec3, leaves: BlockState, first_color: i32) {
    let (points, _) = spline::line_steps(start, end, origin);
    let count = points.len() as i32 - 1;
    for (at, point) in points.into_iter().enumerate() {
        let at = at as i32;
        let color = if at == count { 7 } else { floor(f64::from(at as f32 / count as f32 * 7.0 + 0.5)) + first_color };
        if can_be_replaced(level.block(point)) {
            set(level, random, point, colored(leaves, color));
        }
    }
}
