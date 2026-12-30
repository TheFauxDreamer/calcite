//! Better End's mountains (`MountainStructure`, `PaintedMountainStructure`).

use calcite_data::BlockState;
use calcite_nbt::{Compound, Tag};
use calcite_random::{LegacyRandom, RandomSource};
use calcite_worldgen::Biome;
use calcite_worldgen::feature::betterend::maths::{between, float_between, floor};
use calcite_worldgen::noise::OpenSimplexNoise;
use calcite_worldgen::state;

use super::voxels::{load_states, state_tag};
use super::{BetterEndPiece, Columns, NamedBiome, biome_of, drawn_column, free_height, position};
use crate::context::Context;
use crate::geometry::BoundingBox;
use crate::piece::Piece;
use crate::save::{Problem, Writer};

pub struct Mountain {
    pub center: [i32; 3],
    pub radius: f32,
    pub height: f32,
    pub biome: NamedBiome,
    pub seeds: [i32; 2],
    pub noises: [OpenSimplexNoise; 2],
    /// The layers of a painted mountain.
    pub slices: Option<Vec<BlockState>>,
    /// The ground as it was when the piece first asked, and how much of a mountain that ground lets grow.
    pub surface: Columns<i32>,
    pub heights: Columns<i32>,
    /// The column where a crystal mountain is highest.
    pub peak: Option<[i32; 2]>,
}

pub fn crystal(ctx: &mut Context) -> Vec<Piece> {
    let [x, z] = drawn_column(ctx);
    let y = free_height(ctx, x, z);
    if y <= 5 {
        return Vec::new();
    }
    let center = [x, y, z];
    let biome = biome_of(ctx, center);
    let random = &mut ctx.random;
    let radius = between(50, 100, random) as f32;
    let height = radius * float_between(0.8, 1.2, random);
    vec![piece(random, center, [radius, height], biome, None)]
}

pub fn painted(ctx: &mut Context) -> Vec<Piece> {
    let [x, z] = drawn_column(ctx);
    let y = free_height(ctx, x, z);
    if y <= 50 {
        return Vec::new();
    }
    let center = [x, y, z];
    let biome = biome_of(ctx, center);
    let random = &mut ctx.random;
    let radius = between(50, 100, random) as f32;
    let height = radius * float_between(0.4, 0.6, random);
    let count = floor(f64::from(height * float_between(0.1, 0.35, random) + 1.0));
    let kinds = [state!("minecraft:end_stone"), state!("betterend:flavolite"), state!("betterend:violecite")];
    let slices = (0..count).map(|_| kinds[random.next_int_bounded(3) as usize]).collect();
    vec![piece(random, center, [radius, height], biome, Some(slices))]
}

fn piece(random: &mut LegacyRandom, center: [i32; 3], [radius, height]: [f32; 2], biome: Biome, slices: Option<Vec<BlockState>>) -> Piece {
    let id = random.next_int();
    let seeds = [random.next_int(), random.next_int()];
    BetterEndPiece::Mountain(Mountain::new(center, [radius, height], NamedBiome::of(biome), seeds, slices)).into_piece(id)
}

impl Mountain {
    fn new(center: [i32; 3], [radius, height]: [f32; 2], biome: NamedBiome, seeds: [i32; 2], slices: Option<Vec<BlockState>>) -> Mountain {
        Mountain {
            center,
            radius,
            height,
            biome,
            seeds,
            noises: seeds.map(|seed| OpenSimplexNoise::new(i64::from(seed))),
            slices,
            surface: Columns::default(),
            heights: Columns::default(),
            peak: None,
        }
    }

    pub fn is_painted(&self) -> bool {
        self.slices.is_some()
    }

    pub fn bounding_box(&self) -> BoundingBox {
        ball_box(self.center, self.radius)
    }

    pub fn save(&self, tag: &mut Writer) {
        tag.put("center", Tag::IntArray(self.center.to_vec()));
        tag.put("radius", Tag::Float(self.radius));
        tag.put("height", Tag::Float(self.height));
        self.biome.save(tag);
        tag.int("seed1", self.seeds[0]);
        tag.int("seed2", self.seeds[1]);
        if let Some(slices) = &self.slices {
            tag.put("slises", Tag::List(slices.iter().map(|&slice| Tag::Compound(state_tag(slice))).collect()));
        }
    }

    pub fn load(tag: &Compound, painted: bool, problems: &mut Vec<Problem>) -> Mountain {
        let float = |key: &str| tag.float(key).unwrap_or(0.0);
        let seeds = ["seed1", "seed2"].map(|key| tag.int(key).unwrap_or(0));
        let slices = painted.then(|| load_states(tag.list("slises").unwrap_or_default(), problems));
        Mountain::new(position(tag, "center"), [float("radius"), float("height")], NamedBiome::load(tag), seeds, slices)
    }
}

/// The box around a ball, as far up and down as it is wide.
pub fn ball_box(center: [i32; 3], radius: f32) -> BoundingBox {
    let [min_x, min_y, min_z] = center.map(|at| floor(f64::from(at as f32 - radius)));
    let [max_x, max_y, max_z] = center.map(|at| floor(f64::from(at as f32 + radius + 1.0)));
    BoundingBox::new(min_x, min_y, min_z, max_x, max_y, max_z)
}
