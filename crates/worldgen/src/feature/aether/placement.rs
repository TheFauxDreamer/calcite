use calcite_random::RandomSource;

use super::CONFIG;
use crate::chunk::HeightmapKind;
use crate::feature::defs::IntDef;
use crate::feature::level::LevelReader;
use crate::feature::placement::{bedrock, is_empty};

const TALL_GRASS: &str = "[World Generation, Generate Tall Grass in the Aether]";
const HOLIDAY_ALWAYS: &str = "[World Generation, Generate Holiday Trees always]";
const HOLIDAY_SEASONALLY: &str = "[World Generation, Generate Holiday Trees seasonally]";
const JANUARY: i8 = 1;
const DECEMBER: i8 = 12;

pub fn config_enabled(entry: &str) -> bool {
    let config = CONFIG.read().expect("nothing panics holding the Aether's worldgen config");
    match entry {
        TALL_GRASS => config.tall_grass,
        HOLIDAY_ALWAYS => config.holiday_tree_always,
        HOLIDAY_SEASONALLY => config.holiday_tree_seasonally,
        _ => false,
    }
}

pub fn is_holiday() -> bool {
    let config = CONFIG.read().expect("nothing panics holding the Aether's worldgen config");
    config.holiday_tree_always || config.holiday_tree_seasonally && matches!(calcite_java::time_zone::now().month(), DECEMBER | JANUARY)
}

pub fn improved_layers<L: LevelReader + ?Sized>(
    (heightmap, count, vertical_bounds): (HeightmapKind, &IntDef, i32),
    region: &L,
    random: &mut impl RandomSource,
    [x, _, z]: [i32; 3],
    out: &mut Vec<[i32; 3]>,
) {
    let mut layer = 0;
    loop {
        let mut found = false;
        let mut index = 0;
        while index < count.sample(random) {
            let column_x = random.next_int_bounded(16) + x;
            let column_z = random.next_int_bounded(16) + z;
            let start = region.height(heightmap, column_x, column_z);
            if let Some(position) = on_ground(region, [column_x, start, column_z], layer, vertical_bounds) {
                out.push(position);
                found = true;
            }
            index += 1;
        }
        layer += 1;
        if !found {
            break;
        }
    }
}

fn on_ground<L: LevelReader + ?Sized>(region: &L, [x, start, z]: [i32; 3], wanted: i32, vertical_bounds: i32) -> Option<[i32; 3]> {
    let mut layer = 0;
    for y in (region.min_y() + 1..=start).rev() {
        let below = region.block([x, y - 1, z]);
        let clear = || (y..y.wrapping_add(vertical_bounds)).all(|above| is_empty(region.block([x, above, z])));
        if region.block([x, y, z]).is_air() && !is_empty(below) && below.block() != bedrock() && clear() {
            if layer == wanted {
                return Some([x, y, z]);
            }
            layer += 1;
        }
    }
    None
}
