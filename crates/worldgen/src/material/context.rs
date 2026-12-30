use std::sync::OnceLock;

use calcite_random::{PositionalRandomFactory, RandomSource};

use crate::biome::{Biome, biome};
use crate::biome_columns::BiomeColumns;
use crate::biome_manager::BiomeMask;
use crate::chunk::ChunkBiomeView;
use crate::compile::Function;
use crate::context::{Buffer, SamplerContext};
use crate::definition::{Anchor, ConditionDef, ConditionId, material_conditions};
use crate::material::MaterialSystem;
use crate::material::column_memo::{GradientRun, Plane};
use crate::material::program::Program;
use crate::mth::{floor_f32, map_f64};
use crate::random_state::RandomState;
use crate::sampler::YGate;
use crate::seeding::AnyRandom;
use crate::volume::Volume;

const BELOW_PRELIMINARY_SURFACE: i32 = 8;

struct OreSlab {
    volume: Option<Volume>,
    gate: Option<YGate>,
    density: Option<Buffer>,
    richness: Option<Buffer>,
}

#[derive(Clone, Copy)]
struct Memo {
    stamp: u64,
    value: f64,
}

pub(crate) struct Context<'r, 'c> {
    pub(crate) system: &'r MaterialSystem,
    state: &'r RandomState,
    samplers: &'r mut SamplerContext<'c>,
    biomes: BiomeColumns,
    expected: Volume,
    expected_2d: Volume,
    preliminary: Option<Buffer>,
    pub(super) conditions: &'static [ConditionDef],
    pub(super) programs: Vec<(Biome, Program)>,
    empty_veins: Vec<bool>,
    ore_slabs: Vec<OreSlab>,
    xz_stamp: u64,
    y_stamp: u64,
    pub(super) block_x: i32,
    pub(super) block_z: i32,
    pub(super) gradient_x: i32,
    pub(super) gradient_z: i32,
    pub(super) surface_depth: i32,
    surface: Plane,
    surface_secondary: Plane,
    min_surface_level: (u64, i32),
    pub(super) block_y: i32,
    pub(super) water_height: i32,
    pub(super) stone_below: i32,
    pub(super) stone_above: i32,
    pub(super) bottom_y: i32,
    pub(super) pending_ores: Vec<usize>,
    biome_run: BiomeRun,
    noises_2d: Vec<Plane>,
    noises_3d: Vec<Memo>,
    /// The random behind each rough noise met in this chunk.
    pub(super) roughness: Vec<(ConditionId, AnyRandom)>,
    gradient_runs: Vec<GradientRun>,
}

#[derive(Clone, Copy)]
struct BiomeRun {
    stamp: u64,
    top: i32,
    bottom: i32,
    program: usize,
}

impl Drop for Context<'_, '_> {
    fn drop(&mut self) {
        for slab in self.ore_slabs.drain(..) {
            if let Some(buffer) = slab.density {
                self.samplers.give(buffer);
            }
            if let Some(buffer) = slab.richness {
                self.samplers.give(buffer);
            }
        }
        if let Some(buffer) = self.preliminary.take() {
            self.samplers.give(buffer);
        }
    }
}

impl<'r, 'c> Context<'r, 'c> {
    pub(crate) fn new(
        system: &'r MaterialSystem,
        state: &'r RandomState,
        samplers: &'r mut SamplerContext<'c>,
        biomes: ChunkBiomeView,
        expected: Volume,
        possible: Option<&BiomeMask>,
    ) -> Context<'r, 'c> {
        let unset = Memo { stamp: 0, value: 0.0 };
        let noise_count = system.condition_noises.len();
        let mut context = Context {
            system,
            state,
            samplers,
            biomes: BiomeColumns::new(biomes),
            expected,
            expected_2d: Volume::stepped([expected.size_x, 1, expected.size_z], [expected.min_x, 0, expected.min_z], [expected.step_x, 1, expected.step_z]),
            preliminary: None,
            conditions: material_conditions(),
            programs: Vec::new(),
            empty_veins: Vec::new(),
            ore_slabs: Vec::with_capacity(system.ore_veins.len()),
            xz_stamp: 0,
            y_stamp: 0,
            block_x: 0,
            block_z: 0,
            gradient_x: 0,
            gradient_z: 0,
            surface_depth: 0,
            surface: Plane::default(),
            surface_secondary: Plane::default(),
            min_surface_level: (0, 0),
            block_y: 0,
            water_height: 0,
            stone_below: 0,
            stone_above: 0,
            bottom_y: 0,
            pending_ores: Vec::new(),
            biome_run: BiomeRun { stamp: 0, top: 0, bottom: 0, program: 0 },
            noises_2d: vec![Plane::default(); noise_count],
            noises_3d: vec![unset; noise_count],
            roughness: Vec::new(),
            gradient_runs: vec![GradientRun::default(); system.gradient_randoms.len()],
        };
        for vein in system.vein_densities().enumerate() {
            let slab = context.ore_slab(vein);
            context.ore_slabs.push(slab);
        }
        static ERODED_BADLANDS: OnceLock<Biome> = OnceLock::new();
        let eroded_badlands = *ERODED_BADLANDS.get_or_init(|| biome("minecraft:eroded_badlands"));
        let may_extend_above = possible.is_none_or(|p| p.has(eroded_badlands));
        let ore_empty: Vec<bool> = context
            .ore_slabs
            .iter()
            .map(|slab| {
                slab.density.is_none()
                    && slab.gate.is_none_or(|g| g.outside <= 0.0)
                    && (!may_extend_above
                        || slab.gate.is_some_and(|g| {
                            g.outside <= 0.0 && g.inside.is_none_or(|[_, hi]| hi <= expected.max_y())
                        }))
            })
            .collect();
        context.empty_veins = ore_empty;
        context
    }

    fn ore_slab(&mut self, (vein, density): (usize, Function)) -> OreSlab {
        let expected = self.expected;
        let gate = self.state.y_gate(density, [expected.min_y, expected.max_y()]);
        let volume = match gate {
            None => Some(expected),
            Some(YGate { inside: None, .. }) => None,
            Some(YGate { inside: Some([low, high]), .. }) => {
                let (low, high) = (low.max(expected.min_y), high.min(expected.max_y()));
                (low <= high).then(|| Volume::blocks([expected.size_x, high - low + 1, expected.size_z], [expected.min_x, low, expected.min_z]))
            }
        };
        let density_buf = match volume {
            Some(volume) => {
                let mut buffer = self.samplers.take(volume.len());
                if self.state.sample_vein(self.samplers, (vein, density), &mut buffer, &volume) {
                    Some(buffer)
                } else {
                    self.samplers.give(buffer);
                    None
                }
            }
            None => None,
        };
        OreSlab { volume, gate, density: density_buf, richness: None }
    }

    pub(crate) fn samplers(&mut self) -> &mut SamplerContext<'c> {
        self.samplers
    }

    pub(crate) fn update_xz(&mut self, block_x: i32, block_z: i32, gradient_x: i32, gradient_z: i32) {
        self.xz_stamp += 1;
        self.y_stamp += 1;
        self.block_x = block_x;
        self.block_z = block_z;
        self.gradient_x = gradient_x;
        self.gradient_z = gradient_z;
        let at = [block_x, block_z];
        let surface = self.surface.at(&self.system.surface, &self.expected_2d, at);
        self.surface_depth = self.system.surface_depth(at, surface);
    }

    pub(crate) fn update_y(&mut self, (stone_above, stone_below): (i32, i32), water_height: i32, [block_y, bottom_y]: [i32; 2]) {
        self.y_stamp += 1;
        self.bottom_y = bottom_y;
        self.block_y = block_y;
        self.water_height = water_height;
        self.stone_below = stone_below;
        self.stone_above = stone_above;
    }

    pub(super) fn surface_secondary(&mut self) -> f64 {
        f64::from(self.surface_secondary.at(&self.system.surface_secondary, &self.expected_2d, [self.block_x, self.block_z]))
    }

    pub(super) fn biome_run(&mut self) -> (usize, i32) {
        let y = self.block_y;
        if self.biome_run.stamp != self.xz_stamp || y > self.biome_run.top || y < self.biome_run.bottom {
            let (biome, bottom) = self.biomes.run_below([self.block_x, y, self.block_z], self.bottom_y);
            let program = self.programs.iter().position(|(known, _)| *known == biome).unwrap_or_else(|| {
                self.programs.push((biome, self.system.programs.of(self.system, biome, &self.empty_veins)));
                self.programs.len() - 1
            });
            self.biome_run = BiomeRun { stamp: self.xz_stamp, top: y, bottom, program };
        }
        (self.biome_run.program, self.biome_run.bottom)
    }

    pub(crate) fn min_surface_level(&mut self) -> i32 {
        if self.min_surface_level.0 != self.xz_stamp {
            let function = self.system.preliminary_surface;
            let level = match self.expected_2d.index_of_block(self.block_x, 0, self.block_z) {
                Some(index) => {
                    if self.preliminary.is_none() {
                        let mut buffer = self.samplers.take(self.expected_2d.len());
                        self.state.sample_volume(self.samplers, function, &mut buffer, &self.expected_2d);
                        self.preliminary = Some(buffer);
                    }
                    self.preliminary.as_ref().expect("the buffer is filled")[index]
                }
                None => self.state.sample(self.samplers, function, self.block_x, 0, self.block_z),
            };
            let min = floor_f32(level) + self.surface_depth - BELOW_PRELIMINARY_SURFACE;
            self.min_surface_level = (self.xz_stamp, min);
        }
        self.min_surface_level.1
    }

    pub(super) fn noise(&mut self, noise: u16, is_3d: bool) -> f64 {
        let index = usize::from(noise);
        let sampler = self.system.condition_noise(noise);
        if !is_3d {
            return f64::from(self.noises_2d[index].at(sampler, &self.expected_2d, [self.block_x, self.block_z]));
        }
        let memo = &mut self.noises_3d[index];
        if memo.stamp != self.y_stamp {
            let value = f64::from(sampler.get(f64::from(self.block_x), f64::from(self.block_y), f64::from(self.block_z)));
            *memo = Memo { stamp: self.y_stamp, value };
        }
        memo.value
    }

    pub(super) fn gradient(&mut self, condition: ConditionId, [true_at, false_at]: [i32; 2]) -> (bool, i32) {
        let index = usize::from(condition);
        let factory = self.system.gradient_randoms[index]
            .as_ref()
            .expect("every reachable gradient is prepared");
        let (x, y, z) = (self.block_x, self.block_y, self.block_z);
        let holds = |y: i32| {
            let probability = map_f64(f64::from(y), f64::from(true_at), f64::from(false_at), 1.0, 0.0);
            f64::from(factory.at(x, y, z).next_float()) < probability
        };
        if GradientRun::fits(true_at, false_at) {
            self.gradient_runs[index].at(self.xz_stamp, y, [true_at, false_at], holds)
        } else {
            (holds(y), y)
        }
    }

    pub(super) fn highest_ore_in(&mut self, vein: usize, [low, high]: [i32; 2]) -> Option<i32> {
        let (x, z) = (self.block_x, self.block_z);
        let held = self.ore_slabs[vein].volume.and_then(|volume| {
            let bottom = volume.index_of_block(x, volume.min_y, z)?;
            let (first, last) = (low.max(volume.min_y), high.min(volume.max_y()));
            (first <= last).then_some((volume.min_y, bottom, [first, last]))
        });
        let Some((min_y, bottom, [first, last])) = held else {
            return (low..=high).rev().find(|&y| self.ore_density_at(vein, 0, y) > 0.0);
        };
        if let Some(y) = (last + 1..=high).rev().find(|&y| self.ore_density_at(vein, 0, y) > 0.0) {
            return Some(y);
        }
        if let Some(density) = &self.ore_slabs[vein].density {
            let column = &density[bottom..];
            if let Some(y) = (first..=last).rev().find(|&y| column[(y - min_y) as usize] > 0.0) {
                return Some(y);
            }
        }
        (low..first).rev().find(|&y| self.ore_density_at(vein, 0, y) > 0.0)
    }

    pub(super) fn ore_density(&mut self, vein: usize, buffer: usize) -> f32 {
        self.ore_density_at(vein, buffer, self.block_y)
    }

    pub(super) fn ore_density_at(&mut self, vein: usize, buffer: usize, y: i32) -> f32 {
        let (x, z) = (self.block_x, self.block_z);
        let slab = &self.ore_slabs[vein];
        if buffer == 0
            && let Some(gate) = slab.gate
            && !gate.holds(y)
        {
            return gate.outside;
        }
        if let Some(volume) = slab.volume
            && let Some(index) = volume.index_of_block(x, y, z)
        {
            if buffer == 0 {
                return match &slab.density {
                    Some(buf) => buf[index],
                    None => 0.0,
                };
            }
            if self.ore_slabs[vein].richness.is_none() {
                let function = self.system.ore_veins[vein].richness;
                let mut buf = self.samplers.take(volume.len());
                self.state.sample_volume(self.samplers, function, &mut buf, &volume);
                self.ore_slabs[vein].richness = Some(buf);
            }
            return self.ore_slabs[vein].richness.as_ref().expect("richness was filled")[index];
        }
        let vein = &self.system.ore_veins[vein];
        let function = if buffer == 0 { vein.density } else { vein.richness };
        self.state.sample(self.samplers, function, x, y, z)
    }

    pub(super) fn sample(&mut self, function: Function) -> f32 {
        self.state.sample(self.samplers, function, self.block_x, self.block_y, self.block_z)
    }

    pub(super) fn resolve(&self, anchor: Anchor) -> i32 {
        self.state.anchors().resolve(anchor)
    }
}
