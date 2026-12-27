use std::f32::consts::TAU;

use calcite_data::BlockState;
use calcite_java::mth::{cos, sin};
use calcite_random::RandomSource;

use crate::feature::blocks::{above, block, known, offset, tag};
use crate::feature::defs::ProviderDef;
use crate::feature::level::FeatureLevel;
use crate::feature::tree::Grower;
use crate::feature::tree::decorators::Context;
use crate::feature::tree::trunk::{Attachment, straight};

const AETHER_DIRT: &str = "aether:aether_dirt";
const DIRT: &str = "minecraft:dirt";
const CIRCLE_RADIUS: i32 = 10;

pub fn crystal_foliage<L: FeatureLevel>(tree: &mut Grower<L>, attachment: Attachment, offset_y: i32) {
    let Attachment { position, double_trunk, .. } = attachment;
    for (row, radius) in [0, 1, 1, 1, 1, 2].into_iter().enumerate() {
        let y = offset_y - row as i32;
        if matches!(row, 2 | 4) {
            for [dx, dz] in [[0, -1], [0, 1], [-1, 0], [1, 0]] {
                tree.leaves_row(offset(position, dx, 0, dz), 1, y, double_trunk);
            }
        }
        tree.leaves_row(position, radius, y, double_trunk);
    }
}

pub fn golden_oak_foliage<L: FeatureLevel>(tree: &mut Grower<L>, attachment: Attachment, foliage_height: i32, offset_y: i32) {
    for y in (offset_y - foliage_height..=offset_y).rev() {
        tree.leaves_row(attachment.position, 4, y, attachment.double_trunk);
    }
}

pub fn holiday_foliage<L: FeatureLevel>(tree: &mut Grower<L>, attachment: Attachment, offset_y: i32) {
    let Attachment { position, double_trunk, .. } = attachment;
    let mut row = |[dx, dz]: [i32; 2], radius: i32, y: i32| tree.leaves_row(offset(position, dx, 0, dz), radius, y, double_trunk);
    let disk = |distance: i32| [[distance, 0], [0, distance], [-distance, 0], [0, -distance]];
    let corners = |distance: i32| [[distance, -distance], [-distance, -distance], [distance, distance], [-distance, distance]];
    row([0, 0], 0, offset_y);
    row([0, 0], 1, offset_y - 1);
    row([0, 0], 1, offset_y - 2);
    corners(1).into_iter().for_each(|at| row(at, 0, offset_y - 2));
    disk(1).into_iter().for_each(|at| row(at, 1, offset_y - 3));
    row([0, 0], 2, offset_y - 4);
    disk(3).into_iter().for_each(|at| row(at, 0, offset_y - 4));
    corners(2).into_iter().for_each(|at| row(at, 0, offset_y - 4));
    disk(1).into_iter().for_each(|at| row(at, 2, offset_y - 5));
    row([0, 0], 3, offset_y - 6);
    disk(4).into_iter().for_each(|at| row(at, 0, offset_y - 6));
    disk(2).into_iter().for_each(|at| row(at, 2, offset_y - 7));
}

pub fn crystal_trunk<L: FeatureLevel>(tree: &mut Grower<L>, height: i32, origin: [i32; 3]) -> Vec<Attachment> {
    tree.place_below_trunk(offset(origin, 0, -1, 0));
    straight(tree, 1, height, origin);
    let mut angle = 0.0f32;
    for y in [2, 5] {
        for _ in 0..4 {
            let (dx, dz) = (cos(f64::from(angle)) as i32, sin(f64::from(angle)) as i32);
            tree.place_log(offset(origin, dx, y, dz), None);
            angle += 0.25 * TAU;
        }
    }
    vec![Attachment::new(offset(origin, 0, height, 0), 0, false)]
}

pub fn golden_oak_trunk<L: FeatureLevel>(tree: &mut Grower<L>, height: i32, origin: [i32; 3]) -> Vec<Attachment> {
    tree.place_below_trunk(offset(origin, 0, -1, 0));
    for y in 0..height {
        if y > 4 && tree.random.next_int_bounded(3) > 0 && y < 9 {
            branch(tree, offset(origin, 0, y, 0), y / 4 - 1);
        }
        tree.place_log(offset(origin, 0, y, 0), None);
    }
    vec![Attachment::new(offset(origin, 0, height, 0), 0, false)]
}

fn branch<L: FeatureLevel>(tree: &mut Grower<L>, mut position: [i32; 3], slant: i32) {
    let dx = tree.random.next_int_bounded(3) - 1;
    let dz = tree.random.next_int_bounded(3) - 1;
    let mut placed = 0;
    while placed < tree.random.next_int_bounded(2) + 1 {
        position = offset(position, dx, slant, dz);
        tree.place_log(position, None);
        placed += 1;
    }
}

pub fn holiday_decorations<L: FeatureLevel>(context: &mut Context<L>, provider: &ProviderDef) {
    let Some(&[_, lowest, _]) = context.logs.first() else {
        return;
    };
    let base: Vec<[i32; 3]> = context.logs.iter().filter(|log| log[1] == lowest).copied().collect();
    for log in base {
        decorate_column(context, provider, log, 0.0);
        for z in 1..CIRCLE_RADIUS {
            for x in 0..CIRCLE_RADIUS {
                let squared = x * x + z * z;
                if squared > CIRCLE_RADIUS * CIRCLE_RADIUS {
                    continue;
                }
                let distance = f64::from(squared).sqrt() as f32 / (CIRCLE_RADIUS * CIRCLE_RADIUS) as f32;
                for [dx, dz] in [[x, z], [-x, -z], [-z, x], [z, -x]] {
                    decorate_column(context, provider, offset(log, dx, 0, dz), distance);
                }
            }
        }
    }
}

fn decorate_column<L: FeatureLevel>(context: &mut Context<L>, provider: &ProviderDef, position: [i32; 3], distance: f32) {
    for dy in (-4..=9).rev() {
        let ground = offset(position, 0, dy, 0);
        if !context.is_air(above(ground)) {
            continue;
        }
        let state = context.level.block(ground);
        let is_leaves = |state: BlockState| known().leaves.contains(state.block());
        let grows = tag(AETHER_DIRT).contains(state.block()) || is_leaves(state) || tag(DIRT).contains(state.block());
        if !grows || !context.is_air(offset(ground, 0, 4, 0)) || distance > context.random.next_float() / 2.0 * (1.0 - distance) {
            continue;
        }
        let decoration = if is_leaves(state) { block("minecraft:snow").default_state() } else { context.provided(provider, ground) };
        context.set_block(above(ground), decoration);
    }
}
