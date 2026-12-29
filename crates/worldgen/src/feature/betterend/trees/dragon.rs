use calcite_data::BlockState;
use calcite_random::RandomSource;

use super::super::fill::Fill;
use super::super::ground::is_nylium;
use super::super::maths::{TAU, Vec3, between, float_between, offset_cut};
use super::super::sdf::Sdf;
use super::super::spline::{self, Spline};
use super::super::zone::Zone;
use super::leaves::{at_distance, fill_heart, place_ball, roughen};
use super::{Roots, Wood, or_plant, set, stands_on, waterlog_submerged};
use crate::feature::blocks::{block, offset};
use crate::feature::level::FeatureLevel;
use crate::noise::OpenSimplexNoise;

const BRANCH: [Vec3; 5] = [[0.0, 0.0, 0.0], [0.1, 0.3, 0.0], [0.4, 0.6, 0.0], [0.8, 0.8, 0.0], [1.0, 1.0, 0.0]];
const ROOT: [Vec3; 5] = [[0.0, 1.0, 0.0], [0.1, 0.7, 0.0], [0.3, 0.3, 0.0], [0.7, 0.05, 0.0], [0.8, -0.2, 0.0]];
const BULGE: f32 = 1.5;
const SMALLEST_BALL: f32 = 4.0;

/// The twigs that leave a branch to its side.
fn side(angle: f32) -> Spline {
    let mut side = BRANCH[2..].to_vec();
    spline::offset(&mut side, [-0.4, -0.6, 0.0]);
    spline::rotate(&mut side, angle);
    spline::offset(&mut side, [0.4, 0.6, 0.0]);
    side
}

pub fn dragon_tree<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3]) -> bool {
    if !stands_on(level, position, is_nylium) {
        return false;
    }
    let wood = Wood::of("dragon_tree");
    let leaves = block("betterend:dragon_tree_leaves").default_state();
    let replace = or_plant(leaves.block());
    let zone = Zone::of(level);
    let size = between(10, 25, random) as f32;
    let mut trunk = spline::make([0.0; 3], [0.0, size, 0.0], 6);
    spline::offset_parts(&mut trunk, random, [1.0, 0.0, 1.0]);
    if !spline::can_generate(&trunk, 1.0, position, level, replace, zone) {
        return false;
    }
    set(level, random, position, BlockState::AIR);
    let crown = offset_cut(position, spline::point(&trunk, 3.5));
    let noise = OpenSimplexNoise::new(random.next_long());
    let radius = size * float_between(0.5, 0.7, random);
    cap(level, random, crown, radius, &noise, zone, wood, leaves);
    let roots = Roots { curve: &ROOT, state: wood.bark, replace: &replace, fitted: true, forced: false };
    roots.place(level, random, offset_cut(position, trunk[0]), radius, (radius * 1.5) as i32, zone);
    let radius = float_between(1.2, 2.3, random);
    Fill::<L::Random>::new(spline::shape(&trunk, radius, 1.2, wood.bark))
        .replacing(replace)
        .ignoring(move |state| wood.has(state))
        .within(zone)
        .post(wood.log_inside())
        .from(level, random, position);
    waterlog_submerged(level, random, position, 24);
    true
}

#[allow(clippy::too_many_arguments)]
fn cap<L: FeatureLevel>(
    level: &mut L,
    random: &mut L::Random,
    position: [i32; 3],
    radius: f32,
    noise: &OpenSimplexNoise,
    zone: Zone,
    wood: Wood,
    leaves: BlockState,
) {
    let count = radius as i32;
    let nominal = radius * 1.15 + 2.0;
    let ball = zone.fit_ball(position, nominal, BULGE, SMALLEST_BALL);
    let fitted = ball / nominal;
    let up = (BRANCH[BRANCH.len() - 1][1] * radius * fitted) as i32;
    let parts = [BRANCH.to_vec(), side(0.5), side(-0.5)];
    for at in 0..count {
        let angle = at as f32 / count as f32 * TAU;
        let scale = radius * float_between(0.85, 1.15, random) * fitted;
        for part in &parts {
            let mut branch = part.clone();
            spline::rotate(&mut branch, angle);
            spline::scale(&mut branch, scale, scale, scale);
            let branch = spline::fit(branch, position, zone, 0.0);
            spline::fill(&branch, level, random, wood.bark, position, or_plant(leaves.block()), Some(zone));
        }
    }
    let center = offset(position, 0, up, 0);
    let radius = zone.fit_ball(center, ball, BULGE, SMALLEST_BALL);
    let sphere = Sdf::sphere(radius, at_distance(leaves, 6));
    let flat = sphere.clone().subtract(sphere.scale(5.0).translate(0.0, -radius * 5.0, 0.0)).scale3(1.0, 0.5, 1.0);
    let shape = roughen(flat, noise, 1.5).randomly_displace(-1.5, 1.5);
    place_ball(level, random, center, shape, wood, zone);
    fill_heart(level, random, center, radius, wood, leaves);
}
