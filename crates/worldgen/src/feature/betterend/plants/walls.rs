//! `WallScatterFeature`: plants on the sides of whatever is around a place.

use calcite_data::{BlockState, Direction};
use calcite_random::RandomSource;

use super::super::fill::set;
use super::super::ground::{is_attached, is_wall_plant, ray};
use super::super::maths::{HORIZONTAL, between, shuffle};
use super::super::zone::Zone;
use crate::chunk::HeightmapKind;
use crate::feature::blocks::{known, relative, with};
use crate::feature::level::{FeatureLevel, LevelReader};
use crate::feature::survive::can_survive;
use crate::feature::traits::is_solid;
use crate::feature::defs::ProviderDef;

const LOWEST: i32 = 10;
const WATER_REACH: i32 = 4;

/// `WallPlantFeature`, and `WallPlantOnLogFeature`, which asks only for a log.
pub fn wall_plants<L: FeatureLevel>(
    level: &mut L,
    random: &mut L::Random,
    [x, _, z]: [i32; 3],
    (plant, radius, on_logs): (&ProviderDef, i32, bool),
) -> bool {
    let top = level.height(HeightmapKind::WorldSurface, x, z);
    let bottom = ray(level, [x, 0, z], Direction::Up, top);
    if top < LOWEST || top < bottom {
        return false;
    }
    let middle = between(bottom, top, random);
    let zone = Zone::of(level);
    let mut directions = HORIZONTAL;
    for x in zone.clamp_x(x - radius)..=zone.clamp_x(x + radius) {
        for y in middle - radius..=middle + radius {
            for z in zone.clamp_z(z - radius)..=zone.clamp_z(z + radius) {
                let position = [x, y, z];
                if random.next_int_bounded(4) != 0 || !level.is_empty_block(position) || is_over_water(level, position) {
                    continue;
                }
                shuffle(&mut directions, random);
                for direction in directions {
                    let plant = towards(plant.state(level, random, position), direction);
                    let fits = if on_logs {
                        known().logs.contains(level.block(direction.opposite().relative(position)).block())
                    } else {
                        can_survive(plant, level, position)
                    };
                    if fits {
                        set(level, random, position, plant);
                        break;
                    }
                }
            }
        }
    }
    true
}

fn towards(plant: BlockState, direction: Direction) -> BlockState {
    if is_wall_plant(plant) || is_attached(plant) { with(plant, "facing", direction.name()) } else { plant }
}

fn is_over_water<L: LevelReader>(level: &L, position: [i32; 3]) -> bool {
    for depth in 1..=WATER_REACH {
        let under = relative(position, Direction::Down, depth);
        if !level.fluid(under).is_empty() {
            return true;
        }
        if is_solid(level.block(under)) {
            return false;
        }
    }
    false
}
