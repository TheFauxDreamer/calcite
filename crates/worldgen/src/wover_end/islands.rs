//! Better End's own floating islands (`TerrainGenerator`, `IslandLayer`), which a world has in place of vanilla's End
//! terrain when its generator's version is `paulevs`. Three layers of islands, each a cone on an upside-down cone with a
//! rough top, one per cell of the layer's grid.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, PoisonError};

use calcite_java::mth::{cos, sin};
use calcite_random::{LegacyRandom, RandomSource};

use crate::noise::OpenSimplexNoise;

const FADE: f32 = 27.0;
const VOID: f32 = -1.0;
const MIDDLE_ISLAND: [i32; 3] = [0, 64, 0];
const MIDDLE_ISLAND_SCALE: f32 = 1.3;
const OUTER_ISLANDS_FROM: f32 = 1000.0;
const UNSHAPED: f32 = 0.05;
const KEPT_COLUMNS: usize = 1 << 16;

/// `LayerOptions`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayerOptions {
    pub distance: f32,
    pub scale: f32,
    pub average_height: f32,
    pub height_variation: f32,
    pub coverage: f32,
    pub has_middle_island: bool,
}

impl LayerOptions {
    fn clamped(self) -> LayerOptions {
        LayerOptions {
            distance: self.distance.clamp(1.0, 8192.0),
            scale: self.scale.clamp(0.1, 1024.0),
            average_height: self.average_height.clamp(0.0, 1.0),
            height_variation: self.height_variation.clamp(0.0, 1.0),
            coverage: 0.9999 - self.coverage.clamp(0.0, 1.0) * 2.0,
            has_middle_island: self.has_middle_island,
        }
    }
}

/// What the mod's settings say of the islands (`GeneratorOptions`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IslandOptions {
    /// The big, medium and small islands.
    pub layers: [LayerOptions; 3],
    pub has_middle_island: bool,
    /// Whether the End's biomes follow the islands (`use_new_generator`).
    pub places_biomes: bool,
}

impl IslandOptions {
    pub const DEFAULT: IslandOptions = {
        const fn layer(distance: f32, scale: f32, height_variation: f32, has_middle_island: bool) -> LayerOptions {
            LayerOptions { distance, scale, average_height: 0.546_875, height_variation, coverage: 0.5, has_middle_island }
        }
        IslandOptions {
            layers: [layer(300.0, 200.0, 0.078_125, false), layer(150.0, 100.0, 0.156_25, true), layer(60.0, 50.0, 0.234_375, false)],
            has_middle_island: true,
            places_biomes: true,
        }
    };
}

/// `MHelper.floor`, which takes whole numbers below zero one too low.
fn floor(value: f64) -> i32 {
    if value < 0.0 { (value - 1.0) as i32 } else { value as i32 }
}

fn less(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

fn more(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

fn length(x: f32, z: f32) -> f32 {
    (x * x + z * z).sqrt()
}

/// `SDFCappedCone` in an `SDFTranslate`.
struct Cone {
    bottom: f32,
    top: f32,
    half_height: f32,
    middle: f32,
}

impl Cone {
    fn new(bottom: f32, top: f32, height: f32, min_y: f32) -> Cone {
        let half_height = height * 0.5;
        Cone { bottom, top, half_height, middle: min_y + half_height }
    }

    fn distance(&self, across: f32, y: f32) -> f32 {
        let y = y - self.middle;
        let k2 = [self.top - self.bottom, 2.0 * self.half_height];
        let ca = [across - less(across, if y < 0.0 { self.bottom } else { self.top }), y.abs() - self.half_height];
        let dot = |a: [f32; 2], b: [f32; 2]| a[0] * b[0] + a[1] * b[1];
        let along = (dot([self.top - across, self.half_height - y], k2) / dot(k2, k2)).clamp(0.0, 1.0);
        let cb = [across - self.top + k2[0] * along, y - self.half_height + k2[1] * along];
        let sign = if cb[0] < 0.0 && ca[1] < 0.0 { -1.0 } else { 1.0 };
        sign * less(dot(ca, ca), dot(cb, cb)).sqrt()
    }
}

/// `SDFSmoothUnion`.
fn smooth_union(a: f32, b: f32, radius: f32) -> f32 {
    let h = (0.5 + 0.5 * (b - a) / radius).clamp(0.0, 1.0);
    crate::mth::lerp(h, b, a) - radius * h * (1.0 - h)
}

/// The cones every island is made of, from the lowest to the highest.
static CONES: LazyLock<[Cone; 4]> =
    LazyLock::new(|| [Cone::new(0.0, 0.4, 0.2, -0.3), Cone::new(0.4, 0.5, 0.1, -0.1), Cone::new(0.5, 0.45, 0.03, 0.0), Cone::new(0.45, 0.0, 0.02, 0.03)]);

struct Layer {
    options: LayerOptions,
    min_y: f32,
    max_y: f32,
    nearest_cell: i64,
    seed: i32,
    noise: OpenSimplexNoise,
}

struct Island {
    center: [i32; 3],
    scale: f32,
}

/// An island as one column goes through it. The island's own coordinates, and how much its top rises there.
struct Crossed {
    center_y: i32,
    scale: f32,
    across: f32,
    rise: f32,
}

impl Layer {
    /// `IslandLayer`.
    fn new(seed: i32, options: LayerOptions) -> Layer {
        let options = options.clamped();
        Layer {
            min_y: options.average_height - options.height_variation,
            max_y: options.average_height + options.height_variation,
            nearest_cell: i64::from(crate::mth::floor_f32(OUTER_ISLANDS_FROM / options.distance)),
            options,
            seed,
            noise: OpenSimplexNoise::new(i64::from(seed)),
        }
    }

    fn random(&self, x: i32, z: i32) -> LegacyRandom {
        let h = self.seed.wrapping_add(x.wrapping_mul(374_761_393)).wrapping_add(z.wrapping_mul(668_265_263));
        let h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
        LegacyRandom::new(i64::from(h ^ (h >> 16)))
    }

    /// `IslandLayer.updatePositions`: the islands in the cells around a place.
    fn islands_around(&self, [x, z]: [f64; 2], max_height: i32, middle: &Middle) -> Vec<Island> {
        let distance = self.options.distance;
        let cell = [x, z].map(|along| floor(along / f64::from(distance)));
        let mut islands = Vec::with_capacity(10);
        let near_middle = middle.exists && cell.iter().all(|along| along.wrapping_abs() < middle.size);
        for cell_x in cell[0] - 1..=cell[0] + 1 {
            for cell_z in cell[1] - 1..=cell[1] + 1 {
                if i64::from(cell_x) * i64::from(cell_x) + i64::from(cell_z) * i64::from(cell_z) <= self.nearest_cell {
                    continue;
                }
                let mut random = self.random(cell_x, cell_z);
                let x = f64::from((cell_x as f32 + random.next_float()) * distance);
                let y = f64::from((self.min_y + random.next_float() * (self.max_y - self.min_y)) * max_height as f32);
                let z = f64::from((cell_z as f32 + random.next_float()) * distance);
                if self.noise.eval_2d(x * 0.01, z * 0.01) <= f64::from(self.options.coverage) {
                    continue;
                }
                let center = [x as i32, y as i32, z as i32];
                let square = |along: i32| i64::from(along) * i64::from(along);
                if near_middle && square(center[0]) + square(center[2]) < i64::from(middle.radius_squared) {
                    continue;
                }
                islands.push(self.island(center));
            }
        }
        if near_middle && self.options.has_middle_island {
            islands.push(self.island(MIDDLE_ISLAND));
        }
        islands
    }

    fn island(&self, center: [i32; 3]) -> Island {
        let scale = if center[0] == 0 && center[2] == 0 { MIDDLE_ISLAND_SCALE } else { self.random(center[0], center[2]).next_float() + 0.5 };
        Island { center, scale }
    }

    /// `SDFRadialNoiseMap`, which roughens an island's top.
    fn rise(&self, x: f32, z: f32, center: [i32; 3], height: f32) -> f32 {
        static TURN: LazyLock<[f32; 2]> = LazyLock::new(|| [sin(0.5), cos(0.5)]);
        if height == 0.0 {
            return 0.0;
        }
        let radius = 0.5 / (1.0 + height);
        let (x, z) = (x / radius, z / radius);
        let distance = x * x + z * z;
        if distance > 1.0 {
            return 0.0;
        }
        let [sin, cos] = *TURN;
        let offset = |along: i32| f64::from((along & 32767) as i16);
        let x_turned = f64::from(x * cos - z * sin) * 0.75 + offset(center[0]);
        let z_turned = f64::from(z * cos + x * sin) * 0.75 + offset(center[2]);
        let octave = |scale: f64, shift: f64| self.noise.eval_2d(x_turned * scale + shift, z_turned * scale) as f32;
        let noise = self.noise.eval_2d(x_turned, z_turned) as f32 + octave(3.0, 1000.0) * 0.5 + octave(9.0, 1000.0) * 0.2;
        (1.0 - distance.sqrt()) * noise * height
    }

    fn crossed(&self, [x, z]: [f64; 2], max_height: i32, middle: &Middle, height: f32) -> Vec<Crossed> {
        self.islands_around([x, z], max_height, middle)
            .into_iter()
            .map(|Island { center, scale }| {
                let own = |along: f64, center: i32| (along - f64::from(center)) as f32 / self.options.scale / scale;
                let (x, z) = (own(x, center[0]), own(z, center[2]));
                Crossed { center_y: center[1], scale, across: length(x, z), rise: self.rise(x, z, center, height) }
            })
            .collect()
    }

    /// `IslandLayer.getDensity` in a column.
    fn density(&self, islands: &[Crossed], y: f64) -> f32 {
        let [lowest, low, high, highest] = &*CONES;
        let distance = islands.iter().fold(10.0, |nearest, island| {
            let y = (y - f64::from(island.center_y)) as f32 / self.options.scale / island.scale;
            let top = smooth_union(high.distance(island.across, y), highest.distance(island.across, y), 0.02) + island.rise;
            let bottom = smooth_union(lowest.distance(island.across, y), low.distance(island.across, y), 0.02);
            less(nearest, smooth_union(top, bottom, 0.01) * island.scale)
        });
        -distance
    }
}

/// The island in the middle and the void around it.
struct Middle {
    exists: bool,
    size: i32,
    radius_squared: i32,
}

/// A column, bent a little to the side as the noise has it, and the islands it goes through.
struct Column {
    place: [f64; 2],
    layers: [Vec<Crossed>; 3],
}

pub struct Islands {
    layers: [Layer; 3],
    noises: [OpenSimplexNoise; 2],
    middle: Middle,
    pub places_biomes: bool,
    land: Mutex<HashMap<[i32; 2], bool>>,
}

impl Islands {
    /// `TerrainGenerator.initNoise`. `seed` is the obfuscated one that biomes are zoomed with.
    pub fn new(seed: i64, options: &IslandOptions, center_size: i32, inner_void_radius_squared: i32) -> Islands {
        let mut random = LegacyRandom::new(seed);
        let layers = options.layers.map(|layer| Layer::new(random.next_int(), layer));
        let mut noise = || OpenSimplexNoise::new(i64::from(random.next_int()));
        Islands {
            layers,
            noises: [noise(), noise()],
            middle: Middle { exists: options.has_middle_island, size: center_size, radius_squared: inner_void_radius_squared },
            places_biomes: options.places_biomes,
            land: Mutex::new(HashMap::new()),
        }
    }

    fn column(&self, [x, z]: [f64; 2], scale: f64, max_height: i32, height: f32) -> Column {
        let [first, second] = &self.noises;
        let bend = |a: &OpenSimplexNoise, b: &OpenSimplexNoise| a.eval_2d(x * 0.1, z * 0.1) * 20.0 + b.eval_2d(x * 0.2, z * 0.2) * 10.0 + a.eval_2d(x * 0.4, z * 0.4) * 5.0;
        let place = [x * scale + bend(first, second), z * scale + bend(second, first)];
        Column { place, layers: std::array::from_fn(|index| self.layers[index].crossed(place, max_height, &self.middle, height)) }
    }

    fn density(&self, column: &Column, y: f64) -> f32 {
        let of = |index: usize| self.layers[index].density(&column.layers[index], y);
        let mut density = of(0);
        for index in 1..3 {
            if density <= 1.0 {
                density = more(density, of(index));
            }
        }
        if density > -0.5 {
            let [first, second] = &self.noises;
            let [x, z] = column.place;
            let detail = |noise: &OpenSimplexNoise, scale: f64, strength: f64| (noise.eval(x * scale, y * scale, z * scale) * strength + strength) as f32;
            density += detail(first, 0.01, 0.02);
            density += detail(second, 0.05, 0.01);
            density += detail(first, 0.1, 0.005);
        }
        density
    }

    /// `TerrainGenerator.computeColumnDensity` for some of the column's cells, counted from the bottom.
    pub fn sample_column(&self, [x, z]: [i32; 2], [size_xz, size_y]: [i32; 2], max_height: i32, height: f32, cells: impl Iterator<Item = i32>) -> Vec<f32> {
        let column = self.column([x, z].map(f64::from), f64::from(size_xz), max_height, height);
        let fade_from = f64::from(max_height as f32 - FADE - 1.0);
        cells
            .map(|cell| {
                let y = f64::from(cell) * f64::from(size_y);
                if y >= f64::from(max_height) {
                    return VOID;
                }
                let density = self.density(&column, y);
                if y > fade_from { crate::mth::lerp_f64((y - fade_from) / f64::from(FADE), f64::from(density), f64::from(VOID)) as f32 } else { density }
            })
            .collect()
    }

    /// `TerrainGenerator.isLand`, for a column of biomes. Fabric leaves the islands' tops as rough as the terrain made
    /// last had them, so which biome an island's very edge has depends on the order chunks were made in. Here they are as
    /// rough as most biomes have them.
    pub fn is_land(&self, x: i32, z: i32, max_height: i32) -> bool {
        let mut land = self.land.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(&known) = land.get(&[x, z]) {
            return known;
        }
        let column = self.column([x, z].map(|along| f64::from(along >> 1) + 0.5), 8.0, max_height, UNSHAPED);
        let steps = (f64::from(max_height) / 4.0).ceil() as i32;
        let is_land = (0..steps).any(|step| f64::from(self.density(&column, f64::from(step) * 4.0)) > -0.01);
        if land.len() >= KEPT_COLUMNS {
            land.clear();
        }
        land.insert([x, z], is_land);
        is_land
    }
}

/// The columns whose biomes shape the terrain of one, and how much each counts.
static NEIGHBOURS: LazyLock<Vec<([i32; 2], f32)>> = LazyLock::new(|| {
    let mut sum = 0.0;
    let mut neighbours = Vec::new();
    for x in -3..=3 {
        for z in -3..=3 {
            let distance = length(x as f32, z as f32) / 3.0;
            if distance <= 1.0 {
                sum += distance;
                neighbours.push(([x, z], distance));
            }
        }
    }
    neighbours.iter_mut().for_each(|(_, weight)| *weight /= sum);
    neighbours
});

/// `TerrainGenerator.getAverageDepth`. `height_at` gives how rough a biome is, none for one the library knows nothing of.
pub fn average_height([x, z]: [i32; 2], height_at: &mut dyn FnMut([i32; 2]) -> Option<f32>) -> f32 {
    if height_at([x, z]).is_some_and(|height| height < 0.1) {
        return 0.0;
    }
    NEIGHBOURS.iter().fold(0.0, |sum, &([dx, dz], weight)| sum + height_at([x + dx, z + dz]).map_or(0.0, |height| height * weight))
}
