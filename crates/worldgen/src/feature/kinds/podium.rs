use calcite_data::Block;

use crate::feature::FeatureLevel;
use crate::feature::betterend::landmarks;
use crate::template::TemplateLevel;
use crate::feature::blocks::{HORIZONTAL, block, offset, with};

const UPDATE_ALL: u32 = 3;
const RADIUS: i32 = 4;
const HEIGHT: i32 = 32;
const PILLAR: i32 = 4;
const INSIDE_RIM: f64 = 2.5;
const RIM: f64 = 3.5;

fn closer_than([x, y, z]: [i32; 3], [ox, oy, oz]: [i32; 3], distance: f64) -> bool {
    let [dx, dy, dz] = [f64::from(x - ox), f64::from(y - oy), f64::from(z - oz)];
    dx * dx + dy * dy + dz * dz < distance * distance
}

fn replace<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3], wanted: Block, active: bool) {
    if !active {
        level.set_block(random, position, wanted.default_state(), UPDATE_ALL);
        return;
    }
    if level.block(position).block() != wanted {
        level.destroy_block(random, position);
        level.set_block(random, position, wanted.default_state(), UPDATE_ALL);
    }
}

pub fn place<L: TemplateLevel>(level: &mut L, random: &mut L::Random, origin: [i32; 3], active: bool) -> bool {
    let origin = match landmarks::changes().map(|changes| landmarks::place_podium(changes, level, random, active)) {
        Some(Ok(placed)) => return placed,
        Some(Err(moved)) => moved,
        None => origin,
    };
    let bedrock = block("minecraft:bedrock");
    for dz in -RADIUS..=RADIUS {
        for dy in -1..=HEIGHT {
            for dx in -RADIUS..=RADIUS {
                let position = offset(origin, dx, dy, dz);
                let inside_rim = closer_than(position, origin, INSIDE_RIM);
                if !inside_rim && !closer_than(position, origin, RIM) {
                    continue;
                }
                if dy < 0 {
                    if inside_rim {
                        level.set_block(random, position, bedrock.default_state(), UPDATE_ALL);
                    } else {
                        replace(level, random, position, block("minecraft:end_stone"), active);
                    }
                } else if dy > 0 {
                    replace(level, random, position, block("minecraft:air"), active);
                } else if !inside_rim {
                    level.set_block(random, position, bedrock.default_state(), UPDATE_ALL);
                } else if active {
                    replace(level, random, position, block("minecraft:end_portal"), true);
                } else {
                    level.set_block(random, position, block("minecraft:air").default_state(), UPDATE_ALL);
                }
            }
        }
    }
    for y in 0..PILLAR {
        level.set_block(random, offset(origin, 0, y, 0), bedrock.default_state(), UPDATE_ALL);
    }
    let torch = block("minecraft:wall_torch").default_state();
    for face in HORIZONTAL {
        let [x, y, z] = face.relative(offset(origin, 0, 2, 0));
        level.set_block(random, [x, y, z], with(torch, "facing", face.name()), UPDATE_ALL);
    }
    true
}
