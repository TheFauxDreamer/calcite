//! Better End's caves (`EndSulphuricCaveStructure`, and `CavePiece`, which no structure makes any more).

use calcite_nbt::{Compound, Tag};
use calcite_random::RandomSource;
use calcite_worldgen::feature::betterend::maths::{between, double_between, floor};

use super::mountain::ball_box;
use super::{BetterEndPiece, drawn_column, free_height, position};
use crate::context::Context;
use crate::geometry::BoundingBox;
use crate::piece::Piece;
use crate::save::Writer;

const LOWEST: i32 = 10;
const WALL: i32 = 5;

pub struct Cave {
    pub center: [i32; 3],
    pub radius: f32,
}

pub struct SulphuricCave {
    pub center: [i32; 3],
    pub radius: f32,
    pub water_level: i32,
    /// How far from the middle each vent is, along x and along z.
    pub vents: [Vec<i32>; 2],
}

pub fn sulphuric_cave(ctx: &mut Context) -> Vec<Piece> {
    let [x, z] = drawn_column(ctx);
    let surface = free_height(ctx, x, z);
    if surface < LOWEST {
        return Vec::new();
    }
    let random = &mut ctx.random;
    let radius = double_between(10.0, 30.0, random) as f32;
    let margin = floor(f64::from(radius * 1.3 + 5.0));
    let whole = floor(f64::from(radius));
    let y = surface - margin - random.next_int_bounded(whole.max(1));
    if y < LOWEST {
        return Vec::new();
    }
    let id = random.next_int();
    let water_level = y + between(floor(f64::from(radius) * 0.8), whole, random);
    let mut vents = [Vec::new(), Vec::new()];
    if random.next_int_bounded(4) == 0 {
        for _ in 0..between(5, 20, random) {
            for along in &mut vents {
                along.push(floor(random.next_gaussian() * 2.0 + 0.5));
            }
        }
    }
    vec![BetterEndPiece::SulphuricCave(SulphuricCave { center: [x, y, z], radius, water_level, vents }).into_piece(id)]
}

impl Cave {
    pub fn bounding_box(&self) -> BoundingBox {
        ball_box(self.center, self.radius)
    }

    pub fn save(&self, tag: &mut Writer) {
        tag.put("center", Tag::IntArray(self.center.to_vec()));
        tag.put("radius", Tag::Float(self.radius));
    }

    pub fn load(tag: &Compound) -> Cave {
        Cave { center: position(tag, "center"), radius: tag.float("radius").unwrap_or(0.0) }
    }
}

impl SulphuricCave {
    /// How far from the middle the cave and its walls go.
    pub fn reach(&self) -> i32 {
        floor(f64::from(self.radius)) + WALL
    }

    pub fn lowest(&self) -> i32 {
        floor(f64::from(self.center[1]) - f64::from(self.reach()) / 1.6)
    }

    pub fn highest(&self) -> i32 {
        floor(f64::from(self.center[1]) + f64::from(self.reach()) / 1.6)
    }

    pub fn bounding_box(&self) -> BoundingBox {
        let ([x, _, z], reach) = (self.center, self.reach());
        BoundingBox::new(x - reach, self.lowest() - 1, z - reach, x + reach, self.highest() + 1, z + reach)
    }

    pub fn save(&self, tag: &mut Writer) {
        tag.put("center", Tag::IntArray(self.center.to_vec()));
        tag.put("radius", Tag::Float(self.radius));
        tag.int("water_level", self.water_level);
        tag.put("vent_dx", Tag::IntArray(self.vents[0].clone()));
        tag.put("vent_dz", Tag::IntArray(self.vents[1].clone()));
    }

    pub fn load(tag: &Compound) -> SulphuricCave {
        let center = position(tag, "center");
        let vents = ["vent_dx", "vent_dz"].map(|key| match tag.get(key) {
            Some(Tag::IntArray(offsets)) => offsets.clone(),
            _ => Vec::new(),
        });
        SulphuricCave { center, radius: tag.float("radius").unwrap_or(0.0), water_level: tag.int("water_level").unwrap_or(center[1]), vents }
    }
}
