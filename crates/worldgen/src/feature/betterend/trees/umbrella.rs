use calcite_data::BlockState;
use calcite_math::{cos, sin};
use calcite_random::RandomSource;

use super::super::fill::Fill;
use super::super::ground::is_nylium;
use super::super::maths::{TAU, Vec3, between, block_pos, float_between, floor, length_2d, length_2d_double};
use super::super::sdf::{self, Sdf};
use super::super::spline;
use super::super::zone::Zone;
use super::{BENT, ROOT, Roots, Wood, or_plant, set, stands_on, waterlog_submerged};
use crate::feature::blocks::{above, below, block, property, with, with_flag};
use crate::feature::level::FeatureLevel;

const BULGE: f32 = 1.1;
const FRUIT_DROP: i32 = 8;

/// The middle of one umbrella, in the world.
#[derive(Clone, Copy)]
struct Center {
    at: [f64; 3],
    radius: f32,
}

impl Center {
    fn distance(&self, [x, _, z]: [i32; 3]) -> f64 {
        length_2d_double(self.at[0] - f64::from(x as f32), self.at[2] - f64::from(z as f32))
    }
}

pub fn umbrella_tree<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3]) -> bool {
    if !stands_on(level, position, is_nylium) {
        return false;
    }
    let zone = Zone::of(level);
    let wood = Wood::of("umbrella_tree");
    let colored = |color: i32| with(block("betterend:umbrella_tree_membrane").default_state(), "color", &color.to_string());
    let membrane = colored(1);
    let fruit = with_flag(block("betterend:umbrella_tree_cluster").default_state(), "natural", true);
    let replace = or_plant(membrane.block());
    let size = between(10, 20, random) as f32;
    let count = (size * 0.15) as i32;
    let spread = TAU / (count * 3) as f32;
    let start = float_between(0.0, TAU, random);
    let mut shape: Option<Sdf> = None;
    let mut centers = Vec::new();
    let scale = float_between(1.0, 1.7, random);
    for at in 0..count {
        let angle = at as f32 / count as f32 * TAU + float_between(0.0, spread, random) + start;
        let mut branch = BENT.to_vec();
        let wide = (size + float_between(0.0, size * 0.5, random)) * 0.7;
        let high = wide * float_between(1.0, 2.0, random);
        spline::scale(&mut branch, wide, high, wide);
        spline::rotate(&mut branch, angle);
        spline::offset_parts(&mut branch, random, [0.5, 0.0, 0.5]);
        fit_branch(&mut branch, position, zone, size, scale);
        if !spline::can_generate(&branch, 1.0, position, level, replace, zone) {
            continue;
        }
        let thick = (scale - 1.0) * 0.4 + 1.0;
        let arm = spline::shape(&branch, 1.2 * thick, 0.8 * thick, wood.bark);
        let mut radius = (size + float_between(0.0, size * 0.5, random)) * 0.4;
        let middle = spline::last(&branch).map(|axis| floor(f64::from(axis)) as f32 + 0.5);
        let [x, z] = [0, 2].map(|axis| sdf::floor(position[axis] as f32 + middle[axis] * scale));
        if let Some(fitted) = zone.fit_radius(x, z, (radius + BULGE) * scale, (size * 0.4 + BULGE) * scale) {
            radius = radius.min(fitted / scale - BULGE);
        }
        let so_far = match shape {
            Some(shape) => shape.union(arm),
            None => arm,
        };
        let umbrella = umbrella(radius, random, membrane, colored(0)).translate(middle[0], middle[1], middle[2]);
        shape = Some(so_far.smooth_union(2.0, umbrella));
        centers.push(Center { at: std::array::from_fn(|axis| f64::from(position[axis]) + f64::from(middle[axis] * scale)), radius: radius * scale });
    }
    let Some(mut shape) = shape else {
        return false;
    };
    if scale > 1.0 {
        shape = shape.scale(scale);
    }
    Fill::<L::Random>::new(shape)
        .replacing(replace)
        .within(zone)
        .post(|info, _| {
            if wood.has(info.above()) && wood.has(info.below()) {
                return wood.log;
            }
            if info.state() != membrane {
                return info.state();
            }
            let at = info.position();
            let mut nearest = (f64::MAX, centers[0]);
            for center in &centers {
                let distance = center.distance(at);
                if distance < nearest.0 {
                    nearest = (distance, *center);
                }
            }
            colored(floor(nearest.0 / f64::from(nearest.1.radius) * 7.0).clamp(1, 7))
        })
        .from(level, random, position);
    let spread = (size * 0.5 + 3.0) * scale;
    let roots = Roots { curve: &ROOT, state: wood.bark, replace: &replace, fitted: true, forced: true };
    roots.place(level, random, position, spread, (spread * 1.5) as i32, zone);
    for center in centers {
        let at = center.at.map(|axis| axis as i32);
        if zone.contains(at) && !level.block(at).is_air() {
            fruits(level, random, center.at, scale, fruit, membrane);
        }
    }
    waterlog_submerged(level, random, position, 32);
    true
}

/// Shortens a branch whose umbrella would not fit.
fn fit_branch(branch: &mut [Vec3], position: [i32; 3], zone: Zone, size: f32, scale: f32) {
    if zone.is_unbounded() {
        return;
    }
    let tip = spline::last(branch).map(|axis| axis * scale);
    let root = branch[0].map(|axis| axis * scale);
    let full = length_2d(tip[0] - root[0], tip[2] - root[2]);
    if full < 0.001 {
        return;
    }
    let fitted = zone.fit_segment(root, tip, position, (size * 0.4 + BULGE) * scale);
    let kept = length_2d(fitted[0] - root[0], fitted[2] - root[2]);
    if kept < full {
        spline::scale(branch, kept / full, 1.0, kept / full);
    }
}

fn umbrella<'a>(radius: f32, random: &mut impl RandomSource, membrane: BlockState, center: BlockState) -> Sdf<'a> {
    let sphere = Sdf::sphere(radius, membrane);
    let hollow = sphere.clone().subtract(sphere.translate(0.0, -4.0, 0.0));
    let angle = random.next_float() * TAU;
    let rays = (float_between(radius, radius * 2.0, random) as i32).max(5);
    let wave = hollow.scale3(1.0, 0.5, 1.0).translate(0.0, 1.0 - radius * 0.5, 0.0).flat_wave(rays, 0.6, angle);
    wave.union(Sdf::sphere(2.5, center))
}

fn fruits<L: FeatureLevel>(level: &mut L, random: &mut L::Random, [x, y, z]: [f64; 3], scale: f32, fruit: BlockState, membrane: BlockState) {
    let count = floor(f64::from(float_between(5.0, 10.0, random) * scale));
    let start = random.next_float() * TAU;
    for at in 0..count {
        let angle = f64::from(at as f32 / count as f32 * TAU + start);
        let distance = f64::from(float_between(1.5, 2.5, random) * scale);
        let mut place = block_pos([x + sin(angle) * distance, y - 1.0, z + cos(angle) * distance]);
        for _ in 0..FRUIT_DROP {
            place = below(place);
            if level.is_empty_block(place) {
                let over = level.block(above(place));
                if over.block() == membrane.block() && matches!(property(over, "color"), Some("0" | "1")) {
                    set(level, random, place, fruit);
                }
                break;
            }
        }
    }
}
