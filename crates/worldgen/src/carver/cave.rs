use calcite_java::mth::{cos, sin};
use calcite_random::{LegacyRandom, RandomSource};

use crate::carver::area::Area;
use crate::carver::mask::{CarvingMask, can_reach, carve_cave};
use crate::carver::starts::CarverStart;
use crate::definition::CaveDef;
use crate::providers::Generation;

const RANGE: i32 = 4;
const TAU: f32 = std::f64::consts::TAU as f32;
const HALF_PI: f32 = std::f64::consts::FRAC_PI_2 as f32;
const PI: f32 = std::f64::consts::PI as f32;
const AREAS: usize = 6;

#[derive(Clone, Copy)]
struct Shape {
    horizontal_multiplier: f64,
    vertical_multiplier: f64,
    floor_level: f64,
}

#[derive(Clone, Copy)]
struct Path {
    seed: i64,
    start: [f64; 3],
    thickness: f32,
    rotation: [f32; 2],
    y_scale: f64,
}

pub struct Tunnel {
    shape: Shape,
    path: Path,
    distance: i32,
    areas: [Area; AREAS],
}

pub struct Room {
    center: [f64; 3],
    horizontal_radius: f64,
    vertical_radius: f64,
    floor_level: f64,
    area: Area,
}

struct Step {
    branch: usize,
    current: i32,
    center: [f64; 3],
    horizontal_radius: f64,
    vertical_radius: f64,
    thickness: f32,
}

pub fn starts(def: &CaveDef, generation: &Generation, random: &mut LegacyRandom, source: [i32; 2], out: &mut Vec<CarverStart>) {
    let max_distance = (RANGE * 2 - 1) << 4;
    let caves = def.count.sample(random);
    for _ in 0..caves {
        let x = f64::from((source[0] << 4) + random.next_int_bounded(16));
        let y = f64::from(def.y.sample(random, generation));
        let z = f64::from((source[1] << 4) + random.next_int_bounded(16));
        let horizontal_multiplier = f64::from(def.horizontal_radius_multiplier.sample(random));
        let vertical_multiplier = f64::from(def.vertical_radius_multiplier.sample(random));
        let start_vertical = f64::from(def.start_vertical_radius_multiplier.sample(random));
        let floor_level = f64::from(def.floor_level.sample(random));
        let shape = Shape { horizontal_multiplier, vertical_multiplier, floor_level };
        let mut tunnels = 1;
        if random.next_int_bounded(4) == 0 {
            let y_scale = f64::from(def.room_vertical_radius_multiplier.sample(random));
            let thickness = 1.0 + random.next_float() * 6.0;
            let horizontal_radius = 1.5 + f64::from(sin(f64::from(HALF_PI)) * thickness);
            out.push(CarverStart::Room(Room::new(source, [x + 1.0, y, z], [horizontal_radius, horizontal_radius * y_scale], floor_level)));
            tunnels += random.next_int_bounded(4);
        }
        for _ in 0..tunnels {
            let horizontal_rotation = random.next_float() * TAU;
            let vertical_rotation = (random.next_float() - 0.5) / 4.0;
            let thickness = thickness(def, random);
            let distance = max_distance - random.next_int_bounded(max_distance / 4);
            let seed = random.next_long();
            let path = Path { seed, start: [x, y, z], thickness, rotation: [horizontal_rotation, vertical_rotation], y_scale: start_vertical };
            out.push(CarverStart::Tunnel(Tunnel::new(source, shape, path, distance)));
        }
    }
}

fn thickness(def: &CaveDef, random: &mut LegacyRandom) -> f32 {
    let mut thickness = def.thickness.sample(random);
    if def.weird_thickness_bias && random.next_int_bounded(10) == 0 {
        thickness *= random.next_float() * random.next_float() * 3.0 + 1.0;
    }
    thickness
}

impl Room {
    fn new(source: [i32; 2], center: [f64; 3], [horizontal_radius, vertical_radius]: [f64; 2], floor_level: f64) -> Room {
        let mut area = Area::default();
        area.cover(source, [center[0], center[2]], horizontal_radius);
        Room { center, horizontal_radius, vertical_radius, floor_level, area }
    }

    pub fn carve(&self, chunk: [i32; 2], offset: [i32; 2], mask: &mut CarvingMask) {
        if self.area.holds(offset) {
            carve_cave(chunk, self.center, [self.horizontal_radius, self.vertical_radius], self.floor_level, mask);
        }
    }
}

impl Tunnel {
    fn new(source: [i32; 2], shape: Shape, path: Path, distance: i32) -> Tunnel {
        let mut areas = [Area::default(); AREAS];
        walk(&shape, &path, 0, [0, distance], &mut |step| {
            let [x, _, z] = step.center;
            let half = usize::from(step.current * 2 >= distance);
            areas[step.branch * 2 + half].cover(source, [x, z], step.horizontal_radius);
            true
        });
        Tunnel { shape, path, distance, areas }
    }

    pub fn carve(&self, chunk: [i32; 2], offset: [i32; 2], mask: &mut CarvingMask) {
        if !self.areas.iter().any(|area| area.holds(offset)) {
            return;
        }
        walk(&self.shape, &self.path, 0, [0, self.distance], &mut |step| {
            let [x, _, z] = step.center;
            if !can_reach(chunk, x, z, step.current, self.distance, step.thickness) {
                return false;
            }
            carve_cave(chunk, step.center, [step.horizontal_radius, step.vertical_radius], self.shape.floor_level, mask);
            true
        });
    }
}

fn walk(shape: &Shape, path: &Path, branch: usize, [step, distance]: [i32; 2], visit: &mut impl FnMut(Step) -> bool) {
    let Path { seed, start: [mut x, mut y, mut z], thickness, rotation: [mut horizontal_rotation, mut vertical_rotation], y_scale } = *path;
    let mut random = LegacyRandom::new(seed);
    let split = random.next_int_bounded(distance / 2) + distance / 4;
    let steep = random.next_int_bounded(6) == 0;
    let mut y_rotation_speed = 0.0f32;
    let mut x_rotation_speed = 0.0f32;
    for current in step..distance {
        let horizontal_radius = 1.5 + f64::from(sin(f64::from(PI * current as f32 / distance as f32)) * thickness);
        let vertical_radius = horizontal_radius * y_scale;
        let cos_x = cos(f64::from(vertical_rotation));
        x += f64::from(cos(f64::from(horizontal_rotation)) * cos_x);
        y += f64::from(sin(f64::from(vertical_rotation)));
        z += f64::from(sin(f64::from(horizontal_rotation)) * cos_x);
        vertical_rotation *= if steep { 0.92 } else { 0.7 };
        vertical_rotation += x_rotation_speed * 0.1;
        horizontal_rotation += y_rotation_speed * 0.1;
        x_rotation_speed *= 0.9;
        y_rotation_speed *= 0.75;
        x_rotation_speed += (random.next_float() - random.next_float()) * random.next_float() * 2.0;
        y_rotation_speed += (random.next_float() - random.next_float()) * random.next_float() * 4.0;
        if current == split && thickness > 1.0 {
            for (branch, side) in [(1, -HALF_PI), (2, HALF_PI)] {
                let seed = random.next_long();
                let thickness = random.next_float() * 0.5 + 0.5;
                let rotation = [horizontal_rotation + side, vertical_rotation / 3.0];
                walk(shape, &Path { seed, start: [x, y, z], thickness, rotation, y_scale: 1.0 }, branch, [current, distance], visit);
            }
            return;
        }
        if random.next_int_bounded(4) != 0 {
            let horizontal_radius = horizontal_radius * shape.horizontal_multiplier;
            let vertical_radius = vertical_radius * shape.vertical_multiplier;
            if !visit(Step { branch, current, center: [x, y, z], horizontal_radius, vertical_radius, thickness }) {
                return;
            }
        }
    }
}
