use calcite_data::BlockState;
use calcite_random::RandomSource;

use super::super::fill::Fill;
use super::super::ground::{is_nylium, replaceable_or_plant};
use super::super::maths::{TAU, between, float_between, floor, length_2d};
use super::super::sdf::Sdf;
use super::super::spline;
use super::super::zone::Zone;
use super::{ROOT, Roots, Wood, stands_on, waterlog_submerged};
use crate::feature::blocks::{block, offset, with};
use crate::feature::level::FeatureLevel;

const SMALLEST_CAP: f32 = 1.5;

pub fn jellyshroom<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3]) -> bool {
    if !stands_on(level, position, is_nylium) {
        return false;
    }
    let zone = Zone::of(level);
    let wood = Wood::of("jellyshroom");
    let membrane = block("betterend:jellyshroom_cap_purple").default_state();
    let height = between(5, 8, random) as f32;
    let foot = height * float_between(0.15, 0.25, random);
    let mut stem = spline::make([0.0, -1.0, 0.0], [0.0, height, 0.0], 3);
    spline::offset_parts(&mut stem, random, [0.5, 0.0, 0.5]);
    let trunk = spline::shape(&stem, foot, 0.8, wood.bark);
    let radius = height * float_between(0.7, 0.9, random);
    let radius = if radius < SMALLEST_CAP { SMALLEST_CAP } else { radius };
    let [x, y, z] = spline::last(&stem);
    let cap = cap(radius, random, membrane).translate(x, y, z);
    Fill::<L::Random>::new(trunk.smooth_union(3.0, cap))
        .replacing(replaceable_or_plant)
        .within(zone)
        .post(move |info, _| {
            let state = info.state();
            if wood.has(state) {
                if wood.has(info.above()) && wood.has(info.below()) {
                    return wood.log;
                }
            } else if state.block() == membrane.block() {
                let at = info.position();
                let dx = (at[0] - position[0]) as f32 - x;
                let dz = (at[2] - position[2]) as f32 - z;
                let color = floor(f64::from(length_2d(dx, dz) / radius * 7.0)).clamp(0, 7);
                return with(state, "color", &color.to_string());
            }
            state
        })
        .from(level, random, position);
    let spread = height * 0.5;
    let roots = Roots { curve: &ROOT, state: wood.bark, replace: &replaceable_or_plant, fitted: false, forced: false };
    roots.place(level, random, offset(position, 0, 2, 0), spread, (spread * 3.5) as i32, zone);
    waterlog_submerged(level, random, position, 12);
    true
}

fn cap<'a>(radius: f32, random: &mut impl RandomSource, membrane: BlockState) -> Sdf<'a> {
    let sphere = Sdf::sphere(radius, membrane);
    let hollow = sphere.clone().subtract(sphere.translate(0.0, -4.0, 0.0));
    let angle = random.next_float() * TAU;
    let rays = (float_between(radius * 0.5, radius, random) as i32).max(3);
    hollow.scale3(1.0, 0.5, 1.0).translate(0.0, 1.0 - radius * 0.5, 0.0).flat_wave(rays, 0.2, angle)
}
