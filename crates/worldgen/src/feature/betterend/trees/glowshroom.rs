use calcite_data::BlockState;
use calcite_random::RandomSource;

use super::super::fill::Fill;
use super::super::ground::{known, replaceable_or_plant};
use super::super::maths::{HORIZONTAL, TAU, float_between, floor, length_2d};
use super::super::sdf::{self, Sdf};
use super::super::spline;
use super::super::zone::Zone;
use super::{Wood, set, stands_on, waterlog_submerged};
use crate::feature::blocks::{below, block, tag, with, with_flag};
use crate::feature::level::FeatureLevel;
use crate::noise::OpenSimplexNoise;

const CAP_NOISE: i64 = 1234;
const CAP_REACH: f32 = 17.9;
const SMALLEST: f32 = 0.5;

struct Blocks {
    wood: Wood,
    cap: BlockState,
    hymenophore: BlockState,
    fur: BlockState,
}

pub fn mossy_glowshroom<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3]) -> bool {
    let mycelium = block("betterend:end_mycelium");
    stands_on(level, position, |ground| ground.block() == mycelium || ground.block() == known().end_moss) && generate(level, random, position)
}

/// `MossyGlowshroomFeature.grow`, for a sapling.
pub fn grow_mossy_glowshroom<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3]) -> bool {
    stands_on(level, position, |ground| tag("betterend:survives_on/moss_or_mycelium").contains(ground.block())) && generate(level, random, position)
}

/// The head and the roots, around a head at the stem's end.
fn head_and_roots<'a>(blocks: &Blocks, noise: &'a OpenSimplexNoise, [x, _, z]: [i32; 3], [head_x, head_y, head_z]: [f32; 3], angle: f32) -> Sdf<'a> {
    let base = Sdf::capped_cone(1.5, 2.5, 2.5, blocks.cap);
    let bowl = Sdf::capped_cone(2.5, 13.0, 3.0, blocks.cap);
    let hollow = bowl.clone().scale(2.0).translate(0.0, 12.0, 0.0);
    let brim = bowl.translate(0.0, 5.0, 0.0).subtract(hollow.clone());
    let wave = brim.clone().flat_wave(12, 1.3, 0.0);
    let inner = brim.translate(0.0, 1.25, 0.0).scale3(1.2, 1.0, 1.2);
    let glow = Sdf::capped_cone(2.0, 12.5, 3.0, blocks.hymenophore).translate(0.0, 4.25, 0.0).subtract(hollow);
    let head = base.smooth_union(3.0, wave).union(inner).union(glow);
    let (center_x, center_z) = (f64::from(x as f32), f64::from(z as f32));
    let warped = head.map_position(move |[x, y, z]| {
        let out = length_2d(x, z);
        let bend = noise.eval_2d(f64::from(x) * 0.1 + center_x, f64::from(z) * 0.1 + center_z) as f32;
        [x, y + bend * out * 0.3 - out * 0.15, z]
    });
    let placed = warped.translate(0.0, 2.5, 0.0).translate(head_x, head_y, head_z);
    placed.union(Sdf::sphere(4.0, blocks.wood.bark).scale3(1.0, 0.7, 1.0).flat_wave(5, 1.5, angle))
}

fn generate<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3]) -> bool {
    let state = |name: &str| block(name).default_state();
    let blocks = Blocks {
        wood: Wood::of("mossy_glowshroom"),
        cap: state("betterend:mossy_glowshroom_cap"),
        hymenophore: state("betterend:mossy_glowshroom_hymenophore"),
        fur: state("betterend:mossy_glowshroom_fur"),
    };
    let zone = Zone::of(level);
    let height = float_between(10.0, 25.0, random);
    let mut stem = spline::make([0.0; 3], [0.0, height, 0.0], floor(f64::from(height / 4.0)));
    spline::offset_parts(&mut stem, random, [1.0, 0.0, 1.0]);
    let trunk = spline::shape(&stem, 2.1, 1.5, blocks.wood.log);
    let head = spline::last(&stem);
    let scale = float_between(0.75, 1.1, random);
    if !spline::can_generate(&stem, scale, position, level, replaceable_or_plant, zone) {
        return false;
    }
    set(level, random, position, BlockState::AIR);
    let room = zone.headroom(position[0] + sdf::floor(head[0] * scale), position[2] + sdf::floor(head[2] * scale));
    let scale = scale.min(room / CAP_REACH).max(SMALLEST);
    let angle = random.next_float() * TAU;
    let noise = OpenSimplexNoise::new(CAP_NOISE);
    let shape = trunk.smooth_union(4.0, head_and_roots(&blocks, &noise, position, head, angle)).scale(scale);
    let Blocks { wood, cap, hymenophore, fur } = blocks;
    let transition = with_flag(cap, "transition", true);
    Fill::<L>::new(shape)
        .replacing(replaceable_or_plant)
        .within(zone)
        .post(move |info, random| {
            let state = info.state();
            if wood.has(state) {
                if random.next_boolean() && info.above().block() == cap.block() {
                    return transition;
                }
                return if wood.has(info.above()) && wood.has(info.below()) { state } else { wood.bark };
            }
            if state.block() == cap.block() {
                return if wood.has(info.below()) { transition } else { cap };
            }
            if state.block() == hymenophore.block() {
                for direction in HORIZONTAL {
                    if info.beside(direction) == BlockState::AIR {
                        info.add(direction.relative(info.position()), with(fur, "facing", direction.name()));
                    }
                }
                if info.below().block() != hymenophore.block() {
                    info.add(below(info.position()), with(fur, "facing", "down"));
                }
            }
            state
        })
        .from(level, random, position);
    waterlog_submerged(level, random, position, 26);
    true
}
