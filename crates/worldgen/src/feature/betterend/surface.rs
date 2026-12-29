//! What Better End's biomes cover their ground and their caves with (`EndBiome`, `EndCaveBiome`).

use std::sync::OnceLock;

use calcite_data::BlockState;
use calcite_java::mth;

use super::ground::known;
use crate::biome::Biome;
use crate::feature::blocks::{block, with};
use crate::feature::level::LevelReader;
pub use crate::material::wover::split_noise;
use crate::noise::OpenSimplexNoise;
use crate::tables::tables;
use crate::wover_end::{CaveKind, EndBiomeData};

/// `"jade_cave".hashCode()` and `"depth_noise".hashCode()`.
const JADE_WALL_NOISE: i64 = java_hash("jade_cave") as i64;
const JADE_DEPTH_NOISE: i64 = java_hash("depth_noise") as i64;

const fn java_hash(text: &str) -> i32 {
    let bytes = text.as_bytes();
    let mut hash = 0i32;
    let mut at = 0;
    while at < bytes.len() {
        hash = hash.wrapping_mul(31).wrapping_add(bytes[at] as i32);
        at += 1;
    }
    hash
}

fn data(biome: Biome) -> Option<&'static EndBiomeData> {
    tables().end_biomes.iter().find(|entry| entry.biome == biome)
}

/// The top material of a biome that says what its ground is made of (`SurfaceMaterialProvider`).
pub fn provided_top(biome: Biome) -> Option<BlockState> {
    data(biome)?.surface.map(|[top, _]| top)
}

fn materials(biome: Biome) -> [BlockState; 2] {
    data(biome).and_then(|entry| entry.surface).unwrap_or([known().end_stone; 2])
}

pub fn top_material(biome: Biome) -> BlockState {
    materials(biome)[0]
}

pub fn under_material(biome: Biome) -> BlockState {
    materials(biome)[1]
}

/// `EndBiome.sampleTopMaterial`: the ground that is there already, unless it is bare.
pub fn sample_top<L: LevelReader>(level: &L, position: [i32; 3]) -> BlockState {
    let top = level.block(position);
    if known().terrain.contains(top.block()) && top.block() != known().end_stone.block() { top } else { top_material(level.biome(position)) }
}

/// What a cave biome does to the rock around its caves.
#[derive(Clone, Copy)]
pub struct Cave {
    kind: CaveKind,
    /// The floor's block, none where it stays end stone.
    pub floor: Option<BlockState>,
    pub ceiling: Option<BlockState>,
}

impl Cave {
    pub fn of(biome: Biome) -> Option<Cave> {
        let kind = data(biome)?.cave?;
        let top = top_material(biome);
        Some(Cave {
            kind,
            floor: (top.block() != known().end_stone.block()).then_some(top),
            ceiling: (kind == CaveKind::LushAurora).then(|| with(block("betterend:cave_moss").default_state(), "shape", "top")),
        })
    }

    pub fn has_walls(self) -> bool {
        self.kind == CaveKind::Jade
    }

    /// `EndCaveBiome.getWall`: the bands of jadestone in a jade cave.
    pub fn wall(self, [x, y, z]: [i32; 3]) -> Option<BlockState> {
        if !self.has_walls() {
            return None;
        }
        let [x, y, z] = [x, y, z].map(f64::from);
        let jade = jade();
        let depth = jade.depth.eval_2d(x * 0.02, z * 0.02) * 0.2 + 0.5;
        let band = mth::floor((y + jade.wall.eval_2d(x * 0.2, z * 0.2) * 1.5) * depth + 0.5);
        Some(jade.stones[band.wrapping_abs() as usize % 3])
    }
}

struct Jade {
    wall: OpenSimplexNoise,
    depth: OpenSimplexNoise,
    stones: [BlockState; 3],
}

fn jade() -> &'static Jade {
    static JADE: OnceLock<Jade> = OnceLock::new();
    JADE.get_or_init(|| Jade {
        wall: OpenSimplexNoise::new(JADE_WALL_NOISE),
        depth: OpenSimplexNoise::new(JADE_DEPTH_NOISE),
        stones: ["virid", "azure", "sandy"].map(|kind| block(&format!("betterend:{kind}_jadestone")).default_state()),
    })
}
