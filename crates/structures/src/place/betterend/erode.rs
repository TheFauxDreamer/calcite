//! `StructureErode`: wears a structure down, and covers it with the ground of its biome.

use calcite_data::{BlockState, Direction};
use calcite_random::RandomSource;
use calcite_worldgen::feature::betterend::fill::set;
use calcite_worldgen::feature::betterend::ground::{is_end_stone, is_nylium, known};
use calcite_worldgen::feature::betterend::maths::{HORIZONTAL, between, shuffle};
use calcite_worldgen::feature::betterend::surface::provided_top;
use calcite_worldgen::feature::traits::is_solid;
use calcite_worldgen::template::TemplateLevel;

use crate::geometry::BoundingBox;
use crate::place::Placing;

const DROP: i32 = 10;

fn is_invulnerable(state: BlockState) -> bool {
    state.block().destroy_time() < 0.0
}

/// Whether the wear leaves a block alone: it only takes blocks that sound like stone.
fn is_kept(state: BlockState) -> bool {
    is_end_stone(state) || is_nylium(state) || state.block().instrument().name != "basedrum" || is_invulnerable(state)
}

pub fn erode<L: TemplateLevel>(placing: &mut Placing<L>, bounds: BoundingBox, rounds: i32) {
    let mut wear = Wear { placing, bounds, sides: HORIZONTAL, can_break: true };
    for _ in 0..rounds {
        for x in bounds.min_x..=bounds.max_x {
            for z in bounds.min_z..=bounds.max_z {
                wear.column([x, z]);
            }
        }
    }
    for x in bounds.min_x..=bounds.max_x {
        for z in bounds.min_z..=bounds.max_z {
            for y in (bounds.min_y..=bounds.max_y).rev() {
                let position = [x, y, z];
                let state = wear.placing.level.block(position);
                if !is_kept(state) && wear.is_empty([x, y - 1, z]) {
                    wear.set(position, BlockState::AIR);
                    wear.drop(position, state);
                }
            }
        }
    }
}

struct Wear<'p, 'w, L: TemplateLevel> {
    placing: &'p mut Placing<'w, L>,
    bounds: BoundingBox,
    sides: [Direction; 4],
    /// Whether a hole can still be made, of which there is one at most.
    can_break: bool,
}

impl<L: TemplateLevel> Wear<'_, '_, L> {
    fn is_empty(&self, position: [i32; 3]) -> bool {
        self.placing.level.is_empty_block(position)
    }

    fn set(&mut self, position: [i32; 3], state: BlockState) {
        set(self.placing.level, self.placing.random, position, state);
    }

    fn column(&mut self, [x, z]: [i32; 2]) {
        for y in (self.bounds.min_y..=self.bounds.max_y).rev() {
            let position = [x, y, z];
            let state = self.placing.level.block(position);
            if self.can_break && is_invulnerable(state) && self.placing.random.next_int_bounded(8) == 0 && self.is_empty([x, y - 2, z]) {
                self.break_open(position);
                self.can_break = false;
            } else if !is_kept(state) {
                if !state.is_air() && self.placing.random.next_boolean() {
                    self.push_off(position, state);
                    return;
                }
                if self.placing.random.next_int_bounded(8) == 0 && !is_invulnerable(self.placing.level.block([x, y + 1, z])) {
                    self.set(position, BlockState::AIR);
                }
            }
        }
    }

    fn break_open(&mut self, [x, y, z]: [i32; 3]) {
        let reach = between(1, 4, self.placing.random);
        for dx in -reach..=reach {
            for dy in -reach..=reach {
                for dz in -reach..=reach {
                    let at = [x + dx, y + dy, z + dz];
                    if dx * dx + dy * dy + dz * dz <= reach && is_invulnerable(self.placing.level.block(at)) {
                        self.set(at, BlockState::AIR);
                    }
                }
            }
        }
    }

    /// Lets a block fall off to a side that is open.
    fn push_off(&mut self, position: [i32; 3], state: BlockState) {
        shuffle(&mut self.sides, self.placing.random);
        let below = |[x, y, z]: [i32; 3]| [x, y - 1, z];
        let open = self.sides.into_iter().map(|side| side.relative(position)).find(|&beside| self.is_empty(beside) && self.is_empty(below(beside)));
        if let Some(beside) = open {
            self.set(position, BlockState::AIR);
            self.drop(below(beside), state);
        }
    }

    /// Puts a block on the first thing under it, or nowhere if that is too far down.
    fn drop(&mut self, [x, from, z]: [i32; 3], state: BlockState) {
        let landing = (self.bounds.min_y - DROP..=from).rev().find(|y| !self.is_empty([x, y - 1, z]));
        if let Some(y) = landing {
            self.set([x, y, z], state);
        }
    }
}

/// `StructureErode.cover`, which asks for each column's biome at the height it left the last column at.
pub fn cover<L: TemplateLevel>(placing: &mut Placing<L>, bounds: BoundingBox, fallback: Option<BlockState>) {
    let mut biome_y = 0;
    for x in bounds.min_x..=bounds.max_x {
        for z in bounds.min_z..=bounds.max_z {
            let Some(top) = provided_top(placing.level.biome([x, biome_y, z])).or(fallback) else {
                continue;
            };
            for y in (bounds.min_y..=bounds.max_y).rev() {
                let is_ground = known().terrain.contains(placing.level.block([x, y, z]).block());
                if is_ground && !is_solid(placing.level.block([x, y + 1, z])) {
                    set(placing.level, placing.random, [x, y, z], top);
                }
            }
            biome_y = bounds.min_y;
        }
    }
}
