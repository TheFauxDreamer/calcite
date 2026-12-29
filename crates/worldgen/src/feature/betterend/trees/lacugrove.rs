use calcite_data::BlockState;
use calcite_random::RandomSource;

use super::super::fill::Fill;
use super::super::ground::{is_end_stone, is_nylium, replaceable_or_plant};
use super::super::maths::{between, float_between, floor, length_2d_double, offset_cut};
use super::super::sdf::Sdf;
use super::super::spline;
use super::super::zone::Zone;
use super::leaves::{at_distance, fill_heart, place_ball, roughen};
use super::{Wood, set, stands_on, waterlog_submerged};
use crate::feature::blocks::{block, tag};
use crate::feature::level::FeatureLevel;
use crate::noise::OpenSimplexNoise;

const BULGE: f32 = 4.5;
const FEET: i32 = 100;

pub fn lacugrove<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3]) -> bool {
    stands_on(level, position, is_nylium) && generate(level, random, position)
}

/// `LacugroveFeature.grow`, for a sapling.
pub fn grow_lacugrove<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3]) -> bool {
    stands_on(level, position, |ground| tag("betterend:survives_on/moss_or_dust").contains(ground.block())) && generate(level, random, position)
}

fn generate<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3]) -> bool {
    let wood = Wood::of("lacugrove");
    let leaves = block("betterend:lacugrove_leaves").default_state();
    let replace = move |state: BlockState| wood.has(state) || state.block() == leaves.block() || replaceable_or_plant(state);
    let zone = Zone::of(level);
    let size = between(15, 25, random) as f32;
    let mut trunk = spline::make([0.0; 3], [0.0, size, 0.0], 6);
    spline::offset_parts(&mut trunk, random, [1.0, 0.0, 1.0]);
    if !spline::can_generate(&trunk, 1.0, position, level, replace, zone) {
        return false;
    }
    let noise = OpenSimplexNoise::new(random.next_long());
    let radius = float_between(6.0, 8.0, random) * ((size - 15.0) / 20.0 + 1.0);
    let center = offset_cut(position, trunk[4]);
    let radius = zone.fit_ball(center, radius, BULGE, 2.0);
    let ball = roughen(Sdf::sphere(radius, at_distance(leaves, 6)), &noise, 3.0).randomly_displace(-1.5, 1.5);
    let shell = ball.clone().subtract(ball.translate(0.0, -radius - 2.0, 0.0));
    place_ball(level, random, center, shell, wood, zone);
    fill_heart(level, random, center, radius, wood, leaves);
    let radius = float_between(1.2, 1.8, random);
    Fill::<L::Random>::new(spline::shape(&trunk, radius, 0.7, wood.bark))
        .replacing(replace)
        .within(zone)
        .post(wood.log_inside())
        .from(level, random, position);
    spline::fill(&trunk[4..6], level, random, wood.bark, position, replace, Some(zone));
    stilts(level, random, position, wood);
    waterlog_submerged(level, random, position, 16);
    true
}

/// The posts around the trunk's foot.
fn stilts<L: FeatureLevel>(level: &mut L, random: &mut L::Random, [x, y, z]: [i32; 3], wood: Wood) {
    let odd = random.next_int_bounded(2);
    for _ in 0..FEET {
        let [px, pz] = [x, z].map(|axis| f64::from(axis + between(-5, 5, random)));
        let [at_x, at_z] = [px, pz].map(|axis| floor(axis + 0.5));
        if (at_x + at_z + odd) & 1 != 0 {
            continue;
        }
        let height = 3.5 - length_2d_double(px - f64::from(x), pz - f64::from(z)) * 0.5;
        if height <= 0.0 {
            continue;
        }
        let bottom = floor(f64::from(y) - height * 0.5);
        let top = floor(f64::from(y) + height + random.next_double());
        if !(bottom..top).any(|y| is_end_stone(level.block([at_x, y, at_z]))) {
            continue;
        }
        for y in (bottom..top).rev() {
            let at = [at_x, y, at_z];
            let state = level.block(at);
            if !replaceable_or_plant(state) && !is_end_stone(state) {
                break;
            }
            set(level, random, at, if y == top - 1 { wood.bark } else { wood.log });
        }
    }
}
