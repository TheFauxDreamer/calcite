use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::column_levels::ColumnLevels;
use crate::compile::{Compiler, DEFAULT_ISLAND_CELL, Function};
use crate::context::{BufferPool, SamplerContext};
use crate::definition::SettingsDef;
use crate::material::MaterialSystem;
use crate::mth::{chunk_key, floor_f32};
use crate::providers::Generation;
use crate::sampler::{CellPlan, CellSampler, ColumnTiles, CornerColumns, Program, SharedCorners, SharedTiles};
use crate::seeding::{Positional, Seeding};
use crate::sampler::YGate;
use crate::volume::Volume;
use crate::wover_end::{IslandShape, WoverEnd};

pub struct SpawnBound {
    pub function: Function,
    pub min: i64,
    pub max: i64,
}

pub struct RandomState {
    seed: i64,
    program: Program,
    router: [Function; 8],
    aquifers: Option<[Function; 6]>,
    aquifer_random: Positional,
    materials: MaterialSystem,
    density_plan: Option<CellPlan>,
    vein_plans: Vec<Option<CellPlan>>,
    spawn_target: Vec<Vec<SpawnBound>>,
    anchors: Generation,
    buffer_pools: Mutex<Vec<BufferPool>>,
    corners: SharedCorners,
    tiles: SharedTiles,
    column_levels: Mutex<ColumnLevels>,
    usage: Mutex<Usage>,
    islands: Option<(Arc<WoverEnd>, IslandShape)>,
}

#[derive(Default)]
struct Usage {
    contexts: usize,
    idle_since: Option<Instant>,
}

const AQUIFER_RANDOM: &str = "minecraft:aquifer";
const EROSION: usize = 3;
const CHUNK_SURFACE_LEVEL: usize = 6;
const FINAL_DENSITY: usize = 7;
const MAX_BUFFER_POOLS: usize = 16;
const IDLE_TRIM: Duration = Duration::from_secs(30);

impl RandomState {
    pub fn new(seed: i64, settings: &SettingsDef) -> RandomState {
        let anchors = Generation { min_y: settings.min_y, depth: settings.height, sea_level: settings.sea_level };
        RandomState::for_level(seed, settings, anchors, None)
    }

    /// `end` is the End whose own islands the terrain is made of.
    pub fn for_level(seed: i64, settings: &SettingsDef, anchors: Generation, end: Option<Arc<WoverEnd>>) -> RandomState {
        let seeding = Seeding::new(seed, settings.legacy_random_source);
        let mut compiler = Compiler::new(&seeding, anchors);
        let mut compile = |def| compiler.compile(def);
        let mut router = settings.router.map(&mut compile);
        let aquifers = settings.aquifers.map(|aquifers| aquifers.map(&mut compile));
        let islands = end.map(|end| {
            let [min_y, height] = [settings.min_y, settings.height];
            let (density, shape) = compiler.compile_with_islands(settings.router[FINAL_DENSITY], Arc::clone(&end), router[EROSION], [min_y, height]);
            router[FINAL_DENSITY] = density;
            (end, shape.unwrap_or(IslandShape { cell_size: DEFAULT_ISLAND_CELL, min_y, height }))
        });
        let materials = MaterialSystem::new(&seeding, &mut compiler, settings, router[CHUNK_SURFACE_LEVEL]);
        let spawn_target = settings
            .spawn_target
            .iter()
            .map(|point| point.iter().map(|bound| SpawnBound { function: compiler.compile(bound.function), min: bound.min, max: bound.max }).collect())
            .collect();
        let program = compiler.finish();
        RandomState {
            seed,
            density_plan: program.cell_plan(router[FINAL_DENSITY].node),
            vein_plans: materials.vein_densities().map(|density| program.cell_plan(density.node)).collect(),
            program,
            router,
            aquifers,
            aquifer_random: seeding.random_factory(AQUIFER_RANDOM),
            materials,
            spawn_target,
            anchors,
            buffer_pools: Mutex::new(Vec::new()),
            corners: SharedCorners::default(),
            tiles: SharedTiles::default(),
            column_levels: Mutex::new(ColumnLevels::default()),
            usage: Mutex::new(Usage::default()),
            islands,
        }
    }

    pub fn cached_context<'c>(&self) -> SamplerContext<'c> {
        let mut usage = self.usage();
        usage.contexts += 1;
        usage.idle_since = None;
        drop(usage);
        let pool = self.buffer_pools.lock().expect("no thread panics holding the pools").pop();
        let mut ctx = SamplerContext::cached_in(pool.unwrap_or_default());
        ctx.share_corners(SharedCorners::clone(&self.corners));
        ctx.share_tiles(SharedTiles::clone(&self.tiles), self.program.tile_slot_count);
        ctx
    }

    pub fn release_context(&self, ctx: SamplerContext) {
        let pool = ctx.into_pool();
        let mut pools = self.buffer_pools.lock().expect("no thread panics holding the pools");
        if pools.len() < MAX_BUFFER_POOLS {
            pools.push(pool);
        }
        drop(pools);
        let mut usage = self.usage();
        usage.contexts -= 1;
        if usage.contexts == 0 {
            usage.idle_since = Some(Instant::now());
        }
    }

    pub fn trim_if_idle(&self) -> bool {
        let mut usage = self.usage();
        if usage.idle_since.is_none_or(|since| since.elapsed() < IDLE_TRIM) {
            return false;
        }
        usage.idle_since = None;
        *self.buffer_pools.lock().expect("no thread panics holding the pools") = Vec::new();
        *self.corners.lock().expect("no thread panics holding the corners") = CornerColumns::default();
        *self.tiles.lock().expect("no thread panics holding the column tiles") = ColumnTiles::default();
        *self.kept_levels() = ColumnLevels::default();
        true
    }

    fn usage(&self) -> std::sync::MutexGuard<'_, Usage> {
        self.usage.lock().expect("no thread panics holding the generation usage")
    }

    pub fn seed(&self) -> i64 {
        self.seed
    }

    pub fn anchors(&self) -> Generation {
        self.anchors
    }

    pub fn router(&self) -> &[Function; 8] {
        &self.router
    }

    pub fn aquifers(&self) -> Option<&[Function; 6]> {
        self.aquifers.as_ref()
    }

    pub fn climate(&self) -> [Function; 6] {
        [0, 1, 2, 3, 4, 5].map(|index| self.router[index])
    }

    /// The top of Better End's islands in a column, if the terrain is made of them.
    pub(crate) fn island_surface(&self, column: [i32; 2]) -> Option<i32> {
        let (end, shape) = self.islands.as_ref()?;
        Some(end.island_surface(&mut self.program.erosion_sampler(self.router[EROSION].node), column, shape))
    }

    pub(crate) fn erosion(&self, ctx: &mut SamplerContext, [x, y, z]: [i32; 3]) -> f32 {
        self.sample(ctx, self.router[EROSION], x, y, z)
    }

    pub fn final_density(&self) -> Function {
        self.router[FINAL_DENSITY]
    }

    pub fn aquifer_random(&self) -> Positional {
        self.aquifer_random
    }

    pub fn spawn_target(&self) -> &[Vec<SpawnBound>] {
        &self.spawn_target
    }

    pub fn materials(&self) -> &MaterialSystem {
        &self.materials
    }

    pub fn sample(&self, ctx: &mut SamplerContext, function: Function, x: i32, y: i32, z: i32) -> f32 {
        self.program.sample(ctx, function.node, x, y, z)
    }

    pub(crate) fn column_level(&self, ctx: &mut SamplerContext, function: Function, [x, z]: [i32; 2]) -> i32 {
        let point = Volume::blocks([1, 1, 1], [x, 0, z]);
        let shared = !self.program.reads_context(ctx, function.node, &point) && !ctx.volumes_cover(x, z);
        let column = chunk_key(x, z);
        if shared && let Some(level) = self.kept_levels().get(function.node, column) {
            return level;
        }
        let level = floor_f32(self.sample(ctx, function, x, 0, z));
        if shared {
            self.kept_levels().keep(function.node, column, level);
        }
        level
    }

    fn kept_levels(&self) -> std::sync::MutexGuard<'_, ColumnLevels> {
        self.column_levels.lock().expect("no thread panics holding the column levels")
    }

    pub(crate) fn is_flat(&self, function: Function) -> bool {
        self.program.is_flat(function.node)
    }

    pub(crate) fn y_gate(&self, function: Function, heights: [i32; 2]) -> Option<YGate> {
        self.program.y_gate(function.node, heights)
    }

    pub(crate) fn density_cells(&self, volume: &Volume) -> Option<CellSampler<'_>> {
        let plan = self.density_plan.as_ref()?;
        CellSampler::fits(volume).then(|| CellSampler::new(&self.program, plan))
    }

    pub(crate) fn sample_vein(&self, ctx: &mut SamplerContext, (vein, density): (usize, Function), out: &mut [f32], volume: &Volume) -> bool {
        match &self.vein_plans[vein] {
            Some(plan) if CellSampler::fits(volume) => CellSampler::new(&self.program, plan).sample_positive(ctx, out, volume),
            _ => {
                self.sample_volume(ctx, density, out, volume);
                out.iter().any(|&value| value > 0.0)
            }
        }
    }

    pub fn sample_volume(&self, ctx: &mut SamplerContext, function: Function, out: &mut [f32], volume: &Volume) {
        assert!(out.len() == volume.len(), "the buffer doesn't fit the volume");
        self.program.sample_volume(ctx, function.node, out, volume);
    }

    pub(crate) fn sample_density_sign_only(&self, ctx: &mut SamplerContext, function: Function, out: &mut [f32], volume: &Volume) -> bool {
        assert!(out.len() == volume.len(), "the buffer doesn't fit the volume");
        self.program.sample_density_sign_only(ctx, function.node, out, volume)
    }
}
