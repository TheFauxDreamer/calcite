use calcite_data::BlockState;
use calcite_math::{atan2, cos};
use calcite_random::RandomSource;

use super::super::ground::{is_end_stone, is_nylium, known};
use super::super::maths::between;
use super::{Wood, set, stands_on, waterlog_submerged};
use crate::feature::blocks::{below, block, with, with_flag};
use crate::feature::level::FeatureLevel;
use crate::feature::traits::can_be_replaced;

const LIGHT_CHANCE: f32 = 0.6;
const HELIX_TURN: f64 = 1.15;
const HELIX_REACH: f64 = 1.8;
const REACH_BLOCKS: i32 = 2;

fn put<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3], state: BlockState) {
    if can_be_replaced(level.block(position)) {
        set(level, random, position, state);
    }
}

pub fn dragon_helix_tree<L: FeatureLevel>(level: &mut L, random: &mut L::Random, position: [i32; 3]) -> bool {
    if !stands_on(level, position, |ground| is_nylium(ground) || ground.block() == known().end_moss || is_end_stone(ground)) {
        return false;
    }
    let log = Wood::of("dragon_tree").log;
    let leaves = with_flag(block("betterend:lucernia_leaves").default_state(), "persistent", true);
    let height = between(11, 17, random);
    let widest = between(3, 4, random);
    let foliage = between(2, 3, random);
    let [x, y, z] = position;
    let top = y + height;
    let phase = random.next_double() * std::f64::consts::PI * 2.0;
    for up in 0..=height {
        put(level, random, [x, y + up, z], log);
    }
    let lowest = y + foliage;
    let mut skirt = Vec::new();
    for ring in lowest..=top {
        let radius = widest.min((top - ring + 1) / 2);
        let angle = phase + f64::from(ring - lowest) * HELIX_TURN;
        let rim = leaf_ring(level, random, [x, ring, z], radius, angle, leaves);
        if ring == lowest {
            skirt = rim;
        }
    }
    for up in 1..=2 {
        put(level, random, [x, top + up, z], leaves);
    }
    for leaf in skirt {
        if random.next_float() < LIGHT_CHANCE && can_be_replaced(level.block(below(leaf))) {
            let length = between(1, 3, random);
            hang_bulb_vine(level, random, leaf, length);
        }
    }
    waterlog_submerged(level, random, position, widest + REACH_BLOCKS + 1);
    true
}

/// Places a ring of leaves that reaches out further to one side, and returns its outer edge.
fn leaf_ring<L: FeatureLevel>(level: &mut L, random: &mut L::Random, [x, y, z]: [i32; 3], radius: i32, angle: f64, leaves: BlockState) -> Vec<[i32; 3]> {
    let mut rim = Vec::new();
    let scan = radius + REACH_BLOCKS;
    for dx in -scan..=scan {
        for dz in -scan..=scan {
            if dx == 0 && dz == 0 {
                continue;
            }
            let distance = f64::from(dx * dx + dz * dz);
            let towards = cos(atan2(f64::from(dz), f64::from(dx)) - angle).max(0.0);
            let reach = f64::from(radius) + towards * HELIX_REACH;
            if distance > reach * reach {
                continue;
            }
            let at = [x + dx, y, z + dz];
            put(level, random, at, leaves);
            if distance >= (reach - 1.0) * (reach - 1.0) {
                rim.push(at);
            }
        }
    }
    rim
}

fn hang_bulb_vine<L: FeatureLevel>(level: &mut L, random: &mut L::Random, [x, y, z]: [i32; 3], length: i32) {
    let vine = block("betterend:bulb_vine").default_state();
    for down in 1..=length {
        let at = [x, y - down, z];
        if !can_be_replaced(level.block(at)) {
            return;
        }
        let shape = if down == length {
            "bottom"
        } else if down == 1 {
            "top"
        } else {
            "middle"
        };
        set(level, random, at, with(vine, "shape", shape));
    }
}
