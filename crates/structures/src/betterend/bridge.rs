//! The bridges between two pieces of land, one of them an island (`EndBridgeStructure`).

use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::sync::OnceLock;

use calcite_math::{cos, sin};
use calcite_nbt::{Compound, Tag};
use calcite_random::RandomSource;
use calcite_worldgen::Biome;
use calcite_worldgen::tags::IdSet;

use super::{BetterEndPiece, biome_of, free_height, position};
use crate::context::Context;
use crate::geometry::{BoundingBox, java_round};
use crate::piece::Piece;
use crate::save::Writer;

const DIRECTIONS: i32 = 16;
const HEIGHTS: std::ops::RangeInclusive<i32> = 30..=90;
const VOID_MARGIN: i32 = 5;
const HIGHEST_STEP: i32 = 12;

pub struct Bridge {
    pub start: [i32; 3],
    pub end: [i32; 3],
    pub seed: i64,
}

struct Anchor {
    position: [i32; 3],
    angle: f64,
    is_island: bool,
}

impl Anchor {
    fn distance_squared(&self, [x, z]: [i32; 2]) -> i32 {
        let (dx, dz) = (self.position[0] - x, self.position[2] - z);
        dx * dx + dz * dz
    }

    fn joins(&self, other: &Anchor) -> bool {
        let apart = (self.angle - other.angle).abs() % TAU;
        let apart = if apart > PI { TAU - apart } else { apart };
        let span = f64::from(self.distance_squared([other.position[0], other.position[2]])).sqrt();
        (self.is_island || other.is_island) && (self.position[1] - other.position[1]).abs() <= HIGHEST_STEP && apart >= FRAC_PI_2 && (24.0..=96.0).contains(&span)
    }
}

/// Whether a biome is among the small islands, and whether it is among the lands.
fn kind_of(biome: Biome) -> [bool; 2] {
    static TAGS: OnceLock<[IdSet<Biome>; 3]> = OnceLock::new();
    let [islands, highlands, midlands] = TAGS.get_or_init(|| {
        ["small_island", "highland", "midland"].map(|name| IdSet::tagged("minecraft:worldgen/biome", &format!("wunder:is_end/{name}"), |id| id as Biome))
    });
    let has = |set: &IdSet<Biome>| set.members().contains(&biome);
    [has(islands), has(highlands) || has(midlands)]
}

/// The nearest land in a direction.
fn anchor(ctx: &mut Context, [x, z]: [i32; 2], direction: i32) -> Option<Anchor> {
    let angle = TAU * f64::from(direction) / f64::from(DIRECTIONS);
    let (dx, dz) = (cos(angle), sin(angle));
    (16..=96).step_by(8).find_map(|radius| {
        let x = x + java_round(dx * f64::from(radius)) as i32;
        let z = z + java_round(dz * f64::from(radius)) as i32;
        let y = free_height(ctx, x, z);
        if y <= ctx.dimension.min_y + VOID_MARGIN || !HEIGHTS.contains(&y) {
            return None;
        }
        let position = [x, y, z];
        let [is_island, is_land] = kind_of(biome_of(ctx, position));
        (is_island || is_land).then_some(Anchor { position, angle, is_island })
    })
}

pub fn pieces(ctx: &mut Context) -> Vec<Piece> {
    let origin = [ctx.block_x(8), ctx.block_z(8)];
    let mut anchors: Vec<Anchor> = (0..DIRECTIONS).filter_map(|direction| anchor(ctx, origin, direction)).collect();
    anchors.sort_by_key(|anchor| anchor.distance_squared(origin));
    let Some((first, others)) = anchors.split_first() else {
        return Vec::new();
    };
    let Some(second) = others.iter().find(|other| first.joins(other)) else {
        return Vec::new();
    };
    let seed = ctx.random.next_long();
    vec![BetterEndPiece::Bridge(Bridge { start: first.position, end: second.position, seed }).into_piece(seed as i32)]
}

impl Bridge {
    pub fn bounding_box(&self) -> BoundingBox {
        let low = |axis: usize| self.start[axis].min(self.end[axis]);
        let high = |axis: usize| self.start[axis].max(self.end[axis]);
        BoundingBox::new(low(0) - 6, low(1) - 12, low(2) - 6, high(0) + 6, high(1) + 6, high(2) + 6)
    }

    pub fn save(&self, tag: &mut Writer) {
        tag.put("start", Tag::IntArray(self.start.to_vec()));
        tag.put("end", Tag::IntArray(self.end.to_vec()));
        tag.put("seed", Tag::Long(self.seed));
    }

    pub fn load(tag: &Compound) -> Bridge {
        Bridge { start: position(tag, "start"), end: position(tag, "end"), seed: tag.long("seed").unwrap_or(0) }
    }
}
