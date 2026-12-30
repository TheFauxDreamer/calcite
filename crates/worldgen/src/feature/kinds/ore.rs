use std::cell::Cell;

use calcite_data::{BlockState, Direction};
use calcite_java::mth::ceil;
use calcite_java::round_float;
use calcite_random::RandomSource;

use crate::feature::level::FeatureLevel;
use crate::chunk::HeightmapKind;
use crate::feature::defs::OreDef;
use crate::feature::kinds::ore_blob::{Blob, Frame};

const PI: f32 = std::f64::consts::PI as f32;

thread_local! {
    static BLOB: Cell<Blob> = Cell::default();
}

pub fn place<L: FeatureLevel>(def: &OreDef, region: &mut L, random: &mut L::Random, [x, y, z]: [i32; 3]) -> bool {
    let direction = random.next_float() * PI;
    let spread = def.size as f32 / 8.0;
    let max_radius = ceil((def.size as f32 / 16.0 * 2.0 + 1.0) / 2.0);
    let sin = calcite_math::sin(f64::from(direction));
    let cos = calcite_math::cos(f64::from(direction));
    let ends = [
        [f64::from(x) + sin * f64::from(spread), f64::from(x) - sin * f64::from(spread)],
        [f64::from(y + random.next_int_bounded(3) - 2), f64::from(y + random.next_int_bounded(3) - 2)],
        [f64::from(z) + cos * f64::from(spread), f64::from(z) - cos * f64::from(spread)],
    ];
    let reach = ceil(spread);
    let start = [x - reach - max_radius, y - 2 - max_radius, z - reach - max_radius];
    let size_xz = 2 * (reach + max_radius);
    if !region.any_height_at_least(HeightmapKind::OceanFloorWg, [start[0], start[2]], [start[0] + size_xz - 1, start[2] + size_xz - 1], start[1]) {
        return false;
    }
    let mut blob = BLOB.take();
    let frame = Frame { start: [start[0], start[2]], size: size_xz, heights: [region.min_y(), region.max_y()] };
    blob.carve(def.size, ends, &frame, random);
    let placed = fill(def, region, random, &blob, frame.start);
    BLOB.set(blob);
    placed
}

fn fill<L: FeatureLevel>(def: &OreDef, region: &mut L, random: &mut L::Random, blob: &Blob, [x_start, z_start]: [i32; 2]) -> bool {
    let mut placed = 0;
    let skip_air = !def.targets.iter().any(|target| target.target.may_match_air() || target.target.draws_on_air());
    let pure_targets = def.targets.iter().all(|target| target.target.is_pure_state());
    let mut last_hit: (BlockState, usize) = (BlockState::AIR, usize::MAX);
    let mut last_miss: Option<BlockState> = skip_air.then_some(BlockState::AIR);
    for grid_x in blob.columns_x() {
        let x = x_start + grid_x;
        for grid_z in blob.columns_z() {
            let Some([y_min, y_max]) = blob.heights(grid_x, grid_z) else {
                continue;
            };
            let z = z_start + grid_z;
            if pure_targets {
                placed += region.place_ore_column(def, random, x, z, y_min, y_max, skip_air, &mut last_hit, &mut last_miss);
                continue;
            }
            let whole_column = region.ensure_can_write([x, y_min, z]) && (y_max == y_min || region.ensure_can_write([x, y_max, z]));
            for y in y_min..=y_max {
                let position = [x, y, z];
                if !whole_column && !region.ensure_can_write(position) {
                    continue;
                }
                let state = region.section_block(position);
                if skip_air && state == BlockState::AIR {
                    continue;
                }
                for target in def.targets {
                    if target.target.test(state, position, random) {
                        if keeps_air_exposure(def, |at| region.section_block(at), random, position) {
                            region.set_section_block(position, target.state.get());
                            placed += 1;
                        }
                        break;
                    }
                }
            }
        }
    }
    placed > 0
}

pub fn place_scattered<L: FeatureLevel>(def: &OreDef, region: &mut L, random: &mut L::Random, origin: [i32; 3]) -> bool {
    let tries = random.next_int_bounded(def.size + 1);
    for index in 0..tries {
        let reach = index.min(7);
        let mut offset = || round_float((random.next_float() - random.next_float()) * reach as f32);
        let dx = offset();
        let dy = offset();
        let dz = offset();
        let position = [origin[0] + dx, origin[1] + dy, origin[2] + dz];
        let state = region.block(position);
        for target in def.targets {
            if target.target.test(state, position, random) {
                if keeps_air_exposure(def, |at| region.block(at), random, position) {
                    region.set_block(random, position, target.state.get(), 2);
                }
                break;
            }
        }
    }
    true
}

fn keeps_air_exposure(def: &OreDef, block: impl Fn([i32; 3]) -> BlockState, random: &mut impl RandomSource, position: [i32; 3]) -> bool {
    let skip_air_check = if def.discard_chance <= 0.0 {
        true
    } else if def.discard_chance >= 1.0 {
        false
    } else {
        random.next_float() >= def.discard_chance
    };
    skip_air_check || !Direction::ALL.iter().any(|direction| block(direction.relative(position)).is_air())
}
