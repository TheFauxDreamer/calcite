//! Better End's lakes (`EndLakeStructure`, `MegaLakeStructure`, `MegaLakeSmallStructure`).

use calcite_nbt::{Compound, Tag};
use calcite_random::RandomSource;
use calcite_worldgen::feature::betterend::maths::{between, double_between, floor};
use calcite_worldgen::noise::OpenSimplexNoise;

use super::{BetterEndPiece, Columns, NamedBiome, biome_of, drawn_column, free_height, heights_around, position};
use crate::context::Context;
use crate::geometry::BoundingBox;
use crate::piece::Piece;
use crate::save::Writer;

const LOWEST_END_LAKE: i32 = 10;
const END_LAKE_SLOPE: i32 = 5;
const LOWEST_MEGALAKE: i32 = 5;
const MEGALAKE_SLOPE: i32 = 6;
const MEGALAKE_MARGIN: f32 = 90.0;

pub struct EndLake {
    pub center: [i32; 3],
    pub water_level: i32,
    pub radius: f32,
    pub depth: f32,
    pub biome: NamedBiome,
}

pub struct Lake {
    pub center: [i32; 3],
    pub radius: f32,
    pub depth: f32,
    pub seed: i32,
    pub water_level: i32,
    pub biome: NamedBiome,
    pub noise: OpenSimplexNoise,
    /// Whether the lake may be in a column, and how much of it may be there going by the columns around.
    pub allowed: Columns<bool>,
    pub shares: Columns<f32>,
}

pub fn end_lake(ctx: &mut Context) -> Vec<Piece> {
    let [x, z] = drawn_column(ctx);
    let y = free_height(ctx, x, z);
    if y < LOWEST_END_LAKE {
        return Vec::new();
    }
    let radius = double_between(10.0, 20.0, &mut ctx.random) as f32;
    let depth = (f64::from(radius) * 0.5 * double_between(0.8, 1.2, &mut ctx.random)) as f32;
    let mut water_level = y;
    for height in heights_around(ctx, [x, z], floor(f64::from(radius))) {
        if (y - height).abs() > END_LAKE_SLOPE {
            return Vec::new();
        }
        water_level = water_level.min(height);
    }
    let center = [x, y, z];
    let biome = NamedBiome::of(biome_of(ctx, center));
    vec![BetterEndPiece::EndLake(EndLake { center, water_level, radius, depth, biome }).into_piece(ctx.random.next_int())]
}

pub fn megalake(ctx: &mut Context) -> Vec<Piece> {
    lake(ctx, [32, 64], [7, 15])
}

pub fn small_megalake(ctx: &mut Context) -> Vec<Piece> {
    lake(ctx, [20, 40], [5, 10])
}

fn lake(ctx: &mut Context, radii: [i32; 2], depths: [i32; 2]) -> Vec<Piece> {
    let [x, z] = drawn_column(ctx);
    let y = free_height(ctx, x, z);
    let above = [x, ctx.dimension.max_y(), z];
    if y <= LOWEST_MEGALAKE || !ctx.is_valid_biome(above) {
        return Vec::new();
    }
    let radius = between(radii[0], radii[1], &mut ctx.random);
    let depth = between(depths[0], depths[1], &mut ctx.random);
    if heights_around(ctx, [x, z], radius).any(|height| height < y - MEGALAKE_SLOPE) {
        return Vec::new();
    }
    let biome = NamedBiome::of(biome_of(ctx, above));
    let id = ctx.random.next_int();
    let seed = ctx.random.next_int();
    vec![BetterEndPiece::Lake(Lake::new([x, y, z], [radius as f32, depth as f32], seed, y, biome)).into_piece(id)]
}

impl EndLake {
    pub fn bounding_box(&self) -> BoundingBox {
        let [x, y, z] = self.center;
        let reach = floor(f64::from(self.radius) * 1.5) + 10;
        BoundingBox::new(x - reach, self.water_level - floor(f64::from(self.depth)) - 12, z - reach, x + reach, y + 22, z + reach)
    }

    pub fn save(&self, tag: &mut Writer) {
        tag.put("center", Tag::IntArray(self.center.to_vec()));
        tag.int("water_level", self.water_level);
        tag.put("radius", Tag::Float(self.radius));
        tag.put("depth", Tag::Float(self.depth));
        self.biome.save(tag);
    }

    pub fn load(tag: &Compound) -> EndLake {
        let center = position(tag, "center");
        EndLake {
            center,
            water_level: tag.int("water_level").unwrap_or(center[1]),
            radius: tag.float("radius").unwrap_or(0.0),
            depth: tag.float("depth").unwrap_or(0.0),
            biome: NamedBiome::load(tag),
        }
    }
}

impl Lake {
    fn new(center: [i32; 3], [radius, depth]: [f32; 2], seed: i32, water_level: i32, biome: NamedBiome) -> Lake {
        let noise = OpenSimplexNoise::new(i64::from(seed));
        Lake { center, radius, depth, seed, water_level, biome, noise, allowed: Columns::default(), shares: Columns::default() }
    }

    /// How many times wider than deep the lake is.
    pub fn aspect(&self) -> f32 {
        self.radius / self.depth
    }

    pub fn lowest(&self) -> i32 {
        floor(f64::from(self.center[1] as f32 - self.depth - 8.0))
    }

    pub fn highest(&self) -> i32 {
        floor(f64::from(self.center[1] as f32 + self.depth))
    }

    pub fn bounding_box(&self) -> BoundingBox {
        let [x, _, z] = self.center;
        let min = |at: i32| floor(f64::from(at as f32 - self.radius - MEGALAKE_MARGIN));
        let max = |at: i32| floor(f64::from(at as f32 + self.radius + MEGALAKE_MARGIN));
        BoundingBox::new(min(x), self.lowest() - 12, min(z), max(x), self.highest(), max(z))
    }

    pub fn save(&self, tag: &mut Writer) {
        tag.put("center", Tag::IntArray(self.center.to_vec()));
        tag.put("radius", Tag::Float(self.radius));
        tag.put("depth", Tag::Float(self.depth));
        tag.int("seed", self.seed);
        tag.int("water_level", self.water_level);
        self.biome.save(tag);
    }

    pub fn load(tag: &Compound) -> Lake {
        let center = position(tag, "center");
        let sizes = ["radius", "depth"].map(|key| tag.float(key).unwrap_or(0.0));
        Lake::new(center, sizes, tag.int("seed").unwrap_or(0), tag.int("water_level").unwrap_or(center[1]), NamedBiome::load(tag))
    }
}
