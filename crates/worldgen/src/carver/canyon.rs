use calcite_java::mth::{cos, sin};
use calcite_random::{LegacyRandom, RandomSource};

use crate::carver::area::Area;
use crate::carver::mask::{CarvingMask, can_reach, carve_ellipsoid};
use crate::definition::CanyonDef;
use crate::providers::Generation;

const RANGE: i32 = 4;
const TAU: f32 = std::f64::consts::TAU as f32;
const PI: f32 = std::f64::consts::PI as f32;
const AREAS: usize = 4;

pub struct Canyon {
    def: &'static CanyonDef,
    seed: i64,
    start: [f64; 3],
    thickness: f32,
    rotation: [f32; 2],
    distance: i32,
    y_scale: f64,
    areas: [Area; AREAS],
}

struct Step<'w> {
    current: i32,
    center: [f64; 3],
    horizontal_radius: f64,
    vertical_radius: f64,
    widths: &'w [f32],
}

impl Canyon {
    pub fn new(def: &'static CanyonDef, generation: &Generation, random: &mut LegacyRandom, source: [i32; 2]) -> Canyon {
        let max_distance = (RANGE * 2 - 1) * 16;
        let x = f64::from((source[0] << 4) + random.next_int_bounded(16));
        let y = def.y.sample(random, generation);
        let z = f64::from((source[1] << 4) + random.next_int_bounded(16));
        let horizontal_rotation = random.next_float() * TAU;
        let vertical_rotation = def.vertical_rotation.sample(random);
        let y_scale = f64::from(def.y_scale.sample(random));
        let thickness = def.thickness.sample(random);
        let distance = (max_distance as f32 * def.distance_factor.sample(random)) as i32;
        let seed = random.next_long();
        let rotation = [horizontal_rotation, vertical_rotation];
        let mut canyon = Canyon { def, seed, start: [x, f64::from(y), z], thickness, rotation, distance, y_scale, areas: [Area::default(); AREAS] };
        let mut areas = canyon.areas;
        canyon.walk(generation, |step| {
            let [x, _, z] = step.center;
            areas[step.current as usize * AREAS / distance as usize].cover(source, [x, z], step.horizontal_radius);
            true
        });
        canyon.areas = areas;
        canyon
    }

    pub fn carve(&self, generation: &Generation, chunk: [i32; 2], offset: [i32; 2], mask: &mut CarvingMask) {
        if !self.areas.iter().any(|area| area.holds(offset)) {
            return;
        }
        self.walk(generation, |step| {
            let [x, _, z] = step.center;
            if !can_reach(chunk, x, z, step.current, self.distance, self.thickness) {
                return false;
            }
            let skip = |xd: f64, yd: f64, zd: f64, world_y: i32| {
                let index = (world_y - generation.min_y) as usize;
                (xd * xd + zd * zd) * f64::from(step.widths[index - 1]) + yd * yd / 6.0 >= 1.0
            };
            carve_ellipsoid(chunk, step.center, [step.horizontal_radius, step.vertical_radius], mask, skip);
            true
        });
    }

    fn walk(&self, generation: &Generation, mut visit: impl FnMut(Step) -> bool) {
        let Canyon { def, distance, .. } = *self;
        let ([mut x, mut y, mut z], [mut horizontal_rotation, mut vertical_rotation]) = (self.start, self.rotation);
        let mut random = LegacyRandom::new(self.seed);
        let widths = width_factors(def, generation, &mut random);
        let mut y_rotation_speed = 0.0f32;
        let mut x_rotation_speed = 0.0f32;
        for current in 0..distance {
            let mut horizontal_radius = 1.5 + f64::from(sin(f64::from(current as f32 * PI / distance as f32)) * self.thickness);
            let vertical_radius = horizontal_radius * self.y_scale;
            horizontal_radius *= f64::from(def.horizontal_radius_factor.sample(&mut random));
            let vertical_radius = scaled_vertical_radius(def, &mut random, vertical_radius, distance as f32, current as f32);
            let cos_x = cos(f64::from(vertical_rotation));
            let sin_x = sin(f64::from(vertical_rotation));
            x += f64::from(cos(f64::from(horizontal_rotation)) * cos_x);
            y += f64::from(sin_x);
            z += f64::from(sin(f64::from(horizontal_rotation)) * cos_x);
            vertical_rotation *= 0.7;
            vertical_rotation += x_rotation_speed * 0.05;
            horizontal_rotation += y_rotation_speed * 0.05;
            x_rotation_speed *= 0.8;
            y_rotation_speed *= 0.5;
            x_rotation_speed += (random.next_float() - random.next_float()) * random.next_float() * 2.0;
            y_rotation_speed += (random.next_float() - random.next_float()) * random.next_float() * 4.0;
            if random.next_int_bounded(4) != 0 && !visit(Step { current, center: [x, y, z], horizontal_radius, vertical_radius, widths: &widths }) {
                return;
            }
        }
    }
}

fn width_factors(def: &CanyonDef, generation: &Generation, random: &mut LegacyRandom) -> Vec<f32> {
    let mut factor = 1.0f32;
    (0..generation.depth)
        .map(|index| {
            if index == 0 || random.next_int_bounded(def.width_smoothness) == 0 {
                factor = 1.0 + random.next_float() * random.next_float();
            }
            factor * factor
        })
        .collect()
}

fn scaled_vertical_radius(def: &CanyonDef, random: &mut LegacyRandom, radius: f64, distance: f32, current: f32) -> f64 {
    let multiplier = 1.0 - (0.5 - current / distance).abs() * 2.0;
    let factor = def.vertical_radius_default_factor + def.vertical_radius_center_factor * multiplier;
    f64::from(factor) * radius * f64::from(random.next_float() * (1.0 - 0.75) + 0.75)
}
