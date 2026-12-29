//! The structures that are one shape in the air or on the ground: ice stars, giant glowshrooms and small islands.

use std::sync::LazyLock;

use calcite_data::{BlockState, Direction};
use calcite_java::mth;
use calcite_random::{LegacyRandom, RandomSource};
use calcite_worldgen::block;
use calcite_worldgen::feature::betterend::fill::{Fill, Info};
use calcite_worldgen::feature::betterend::maths::{between, float_between};
use calcite_worldgen::feature::betterend::sdf::Sdf;
use calcite_worldgen::feature::betterend::{IceStar, IceStarDef, giant_mossy_glowshroom};
use calcite_worldgen::noise::OpenSimplexNoise;
use calcite_worldgen::state;
use calcite_worldgen::template::states::with;

use super::voxels::Voxels;
use super::{BetterEndPiece, biome_of, drawn_column, free_height};
use crate::context::{Context, Generator};
use crate::geometry::java_round;
use crate::piece::Piece;

const ICE_STAR: IceStarDef = IceStarDef { min_size: 20.0, max_size: 35.0, min_count: 25, max_count: 40 };
const ISLAND_GAPS: f32 = 0.25;
const FLOWER_ISLETS: &str = "betterend:flower_islets";
const PATCH_FREQUENCY: f64 = 0.14;
const PATCH_THRESHOLD: f64 = 0.05;
const WARP_X: i64 = 1_370_165_733;
const WARP_Z: i64 = 267_773_888;

static UNDERSIDE_PATCH: LazyLock<OpenSimplexNoise> = LazyLock::new(|| OpenSimplexNoise::new(1_520_180_709));

fn voxels(random: &mut LegacyRandom, start: [i32; 3], shape: impl FnOnce(&mut LegacyRandom) -> Fill<'static, LegacyRandom>) -> Vec<Piece> {
    let id = random.next_int();
    let mut voxels = Voxels::default();
    shape(random).into_voxels(random, start, |position, state| voxels.set(position, state));
    vec![BetterEndPiece::Voxels(voxels).into_piece(id)]
}

pub fn giant_ice_star(ctx: &mut Context) -> Vec<Piece> {
    let [x, z] = drawn_column(ctx);
    let start = [x, between(32, 128, &mut ctx.random), z];
    voxels(&mut ctx.random, start, |random| IceStar::draw(random, &ICE_STAR).expect("a giant star has spikes").fill(start))
}

pub fn mossy_glowshroom(ctx: &mut Context) -> Vec<Piece> {
    let [x, z] = drawn_column(ctx);
    let y = free_height(ctx, x, z);
    if y <= 5 {
        return Vec::new();
    }
    let start = [x, y, z];
    voxels(&mut ctx.random, start, |random| giant_mossy_glowshroom(random, start))
}

struct Island {
    flowers: bool,
    radius: f32,
    scale: [f32; 3],
    noise_intensity: f32,
    noise_seed: i32,
}

impl Island {
    fn draw(random: &mut impl RandomSource, flowers: bool) -> Island {
        let radius = if flowers { between(6, 12, random) } else { between(12, 17, random) } as f32;
        let major = radius / 0.5;
        let aspect = if flowers { float_between(0.55, 0.9, random) } else { float_between(0.8, 0.95, random) };
        let minor = major * aspect;
        let [x, z] = if random.next_boolean() { [minor, major] } else { [major, minor] };
        let noise_intensity = if flowers { 1.6 } else { 0.8 } / major;
        Island { flowers, radius, scale: [x, major, z], noise_intensity, noise_seed: random.next_int() }
    }

    fn fill(self) -> Fill<'static, LegacyRandom> {
        let bottom = cone([0.0, 0.4], 0.2, -0.3).smooth_union(0.02, cone([0.4, 0.5], 0.1, -0.1));
        let top = cone([0.5, 0.45], 0.03, 0.0).smooth_union(0.02, cone([0.45, 0.0], 0.02, 0.03));
        let top = radial_noise(top, i64::from(self.noise_seed), 0.5, self.noise_intensity);
        let [scale_x, scale_y, scale_z] = self.scale;
        let island = top.smooth_union(0.01, bottom).scale3(scale_x, scale_y, scale_z);
        let warp = [WARP_X, WARP_Z].map(|seed| OpenSimplexNoise::new(i64::from(self.noise_seed) ^ seed));
        let amplitude = self.radius * 0.35;
        let warped = island.map_position(move |[x, y, z]| {
            let bend = |noise: &OpenSimplexNoise| noise.eval_2d(f64::from(x) * 0.22, f64::from(z) * 0.22) as f32 * amplitude;
            [x + bend(&warp[0]), y, z + bend(&warp[1])]
        });
        Fill::new(warped).post(if self.flowers { flower_coat } else { waterfall_coat })
    }
}

fn cone([bottom, top]: [f32; 2], height: f32, min_y: f32) -> Sdf<'static> {
    let half = height * 0.5;
    Sdf::capped_cone(bottom, top, half, state!("minecraft:end_stone")).translate(0.0, min_y + half, 0.0)
}

/// `SDFRadialNoiseMap`: roughness that wears off towards a radius.
fn radial_noise(source: Sdf<'static>, seed: i64, radius: f32, intensity: f32) -> Sdf<'static> {
    let noise = OpenSimplexNoise::new(seed);
    let (sin, cos) = (mth::sin(0.5), mth::cos(0.5));
    source.displace(move |[x, _, z]| {
        let (x, z) = (x / radius, z / radius);
        let squared = x * x + z * z;
        if intensity == 0.0 || squared > 1.0 {
            return 0.0;
        }
        let near = 1.0 - squared.sqrt();
        let turned_x = f64::from(x * cos - z * sin) * 0.75;
        let turned_z = f64::from(z * cos + x * sin) * 0.75;
        let octave = |scale: f64, shift: f64| noise.eval_2d(turned_x * scale + shift, turned_z * scale) as f32;
        near * (octave(1.0, 0.0) + octave(3.0, 1000.0) * 0.5 + octave(9.0, 1000.0) * 0.2) * intensity
    })
}

fn is_under_patch([x, _, z]: [i32; 3], random: &mut LegacyRandom, inside: f32, outside: f32) -> bool {
    let in_patch = UNDERSIDE_PATCH.eval_2d(f64::from(x) * PATCH_FREQUENCY, f64::from(z) * PATCH_FREQUENCY) > PATCH_THRESHOLD;
    random.next_float() < if in_patch { inside } else { outside }
}

fn under([x, y, z]: [i32; 3], down: i32) -> [i32; 3] {
    [x, y - down, z]
}

fn waterfall_coat(info: &mut Info, random: &mut LegacyRandom) -> BlockState {
    let state = info.state();
    if state.block() != block!("minecraft:end_stone") {
        return state;
    }
    if info.beside(Direction::Up).is_air() {
        return state!("betterend:end_moss");
    }
    if info.beside(Direction::Down).is_air() && is_under_patch(info.position(), random, 0.55, 0.05) {
        let length = between(2, 5, random);
        let base = info.position();
        for down in 1..=length {
            let size = (length - down).clamp(0, 7).to_string();
            info.add(under(base, down), with(with(state!("betterend:end_stone_stalactite"), "size", &size), "is_floor", "false"));
        }
    }
    state
}

fn flower_coat(info: &mut Info, random: &mut LegacyRandom) -> BlockState {
    let state = info.state();
    if state.block() != block!("minecraft:end_stone") {
        return state;
    }
    let position = info.position();
    if info.beside(Direction::Up).is_air() {
        if random.next_float() < 0.55 {
            return state!("betterend:sangnum");
        }
        info.add(under(position, 1), state!("betterend:umbralith"));
        return match random.next_float() {
            draw if draw < 0.5 => state!("betterend:pallidium_full"),
            draw if draw < 0.8 => state!("betterend:pallidium_heavy"),
            draw if draw < 0.93 => state!("betterend:pallidium_thin"),
            _ => state!("betterend:pallidium_tiny"),
        };
    }
    if info.beside(Direction::Down).is_air() && is_under_patch(position, random, 0.7, 0.08) {
        let length = between(3, 10, random);
        let vine = match random.next_float() {
            draw if draw < 0.5 => state!("betterend:bulb_vine"),
            draw if draw < 0.75 => state!("betterend:twisted_vine"),
            _ => state!("betterend:jungle_vine"),
        };
        for down in 1..=length {
            let shape = if down == length {
                "bottom"
            } else if down == 1 {
                "top"
            } else {
                "middle"
            };
            info.add(under(position, down), with(vine, "shape", shape));
        }
    }
    state
}

pub fn small_island(ctx: &mut Context) -> Vec<Piece> {
    if ctx.random.next_float() < ISLAND_GAPS {
        return Vec::new();
    }
    let x = between(6, 10, &mut ctx.random);
    let z = between(6, 10, &mut ctx.random);
    let start = [ctx.block_x(x), between(48, 68, &mut ctx.random), ctx.block_z(z)];
    let flowers = calcite_worldgen::biome::biome_name(biome_of(ctx, start)) == FLOWER_ISLETS;
    let island = Island::draw(&mut ctx.random, flowers);
    if overlaps_land(ctx, start, java_round(f64::from(island.radius)) as i32) {
        return Vec::new();
    }
    voxels(&mut ctx.random, start, |_| island.fill())
}

/// Whether the terrain has islands of its own there. Better End works those out even where the End is vanilla's.
fn overlaps_land(ctx: &Context, [x, _, z]: [i32; 3], radius: i32) -> bool {
    let Generator::Noise { noise, biomes, .. } = ctx.dimension.generator else {
        return false;
    };
    let calcite_worldgen::BiomeSource::WoverEnd(end) = biomes else {
        return false;
    };
    let height = noise.shape().height;
    [[0, 0], [radius, 0], [-radius, 0], [0, radius], [0, -radius]].iter().any(|[dx, dz]| end.is_land((x + dx) >> 2, (z + dz) >> 2, height))
}
