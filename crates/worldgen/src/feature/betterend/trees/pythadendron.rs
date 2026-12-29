use calcite_random::RandomSource;

use super::super::fill::Fill;
use super::super::maths::{TAU, Vec3, between, float_between, float_cos, float_sin, floor, offset_cut};
use super::super::sdf::Sdf;
use super::super::spline;
use super::super::zone::Zone;
use super::leaves::{at_distance, place_ball, roughen};
use super::{Wood, or_plant, set, stands_on, waterlog_submerged};
use crate::feature::blocks::block;
use crate::feature::level::FeatureLevel;
use crate::noise::OpenSimplexNoise;
use calcite_data::BlockState;

const BULGE: f32 = 4.5;

struct Tree {
    wood: Wood,
    leaves: BlockState,
    position: [i32; 3],
    zone: Zone,
}

pub fn pythadendron_tree<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3]) -> bool {
    let nylium = block("betterend:chorus_nylium");
    if !stands_on(level, position, |ground| ground.block() == nylium) {
        return false;
    }
    set(level, random, position, BlockState::AIR);
    let zone = Zone::of(level);
    let tree = Tree { wood: Wood::of("pythadendron"), leaves: block("betterend:pythadendron_leaves").default_state(), position, zone };
    let size = between(10, 20, random) as f32;
    let mut trunk = spline::make([0.0; 3], [0.0, size, 0.0], 4);
    spline::offset_parts(&mut trunk, random, [0.7, 0.0, 0.7]);
    let depth = floor(f64::from((size - 10.0) * 3.0 / 10.0 + 1.0));
    let spread = (10.0 - (size - 10.0)) / 10.0 + 1.5;
    let angle = float_between(0.0, TAU, random);
    tree.branch(level, random, spline::last(&trunk), size * spread, angle, depth);
    Fill::<L::Random>::new(spline::shape(&trunk, 1.7, 1.1, tree.wood.bark))
        .replacing(or_plant(tree.leaves.block()))
        .within(zone)
        .post(tree.wood.log_inside())
        .from(level, random, position);
    waterlog_submerged(level, random, position, 28);
    true
}

impl Tree {
    fn branch<L: FeatureLevel>(&self, level: &mut L, random: &mut L::Random, from: Vec3, size: f32, angle: f32, depth: i32) {
        if depth == 0 {
            return;
        }
        let dx = float_cos(angle) * size * 0.15;
        let dz = float_sin(angle) * size * 0.15;
        let [x, y, z] = from;
        let arm = |level: &mut L, random: &mut L::Random, to: Vec3| {
            let mut arm = spline::make(from, to, 5);
            spline::power_offset(&mut arm, size * float_between(1.0, 2.0, random), 4.0);
            spline::offset_parts(&mut arm, random, [0.3, 0.0, 0.3]);
            let replace = or_plant(self.leaves.block());
            let whole = spline::fill(&arm, level, random, self.wood.bark, self.position, replace, Some(self.zone));
            (spline::last(&arm), whole)
        };
        let arms = [arm(level, random, [x + dx, y, z + dz]), arm(level, random, [x - dx, y, z - dz])];
        let noise = OpenSimplexNoise::new(i64::from(random.next_int()));
        if depth < 3 {
            for (end, _) in arms.iter().filter(|(_, whole)| *whole) {
                self.leaves(level, random, offset_cut(self.position, *end), &noise);
            }
        }
        let sizes = [0; 2].map(|_| size * float_between(0.75, 0.95, random));
        let angles = [0; 2].map(|_| angle + std::f32::consts::FRAC_PI_2 + float_between(-0.1, 0.1, random));
        for (at, (end, whole)) in arms.into_iter().enumerate() {
            if whole {
                self.branch(level, random, end, sizes[at], angles[at], depth - 1);
            }
        }
    }

    fn leaves<L: FeatureLevel>(&self, level: &mut L, random: &mut L::Random, position: [i32; 3], noise: &OpenSimplexNoise) {
        let radius = float_between(4.5, 6.5, random);
        let radius = self.zone.fit_ball(position, radius, BULGE, 2.5);
        let ball = roughen(Sdf::sphere(radius, at_distance(self.leaves, 6)).scale3(1.0, 0.6, 1.0), noise, 3.0).randomly_displace(-1.5, 1.5);
        let shell = ball.clone().subtract(ball.translate(0.0, -radius, 0.0));
        place_ball(level, random, position, shell, self.wood, self.zone);
    }
}
