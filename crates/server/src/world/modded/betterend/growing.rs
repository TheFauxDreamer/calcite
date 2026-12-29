//! What Better End's plants grow into: `BasePlantWithAgeBlock.growAdult`, `FeatureSaplingBlock` and the small mushrooms.

use calcite_data::BlockState;
use calcite_worldgen::feature::betterend::{grow_adult, grow_feature};
use calcite_worldgen::feature::named_feature;

use super::super::super::Level;
use super::super::super::blocks::{Pos, UPDATE_ALL, UPDATE_INVISIBLE};
use super::is;

const SMALL_AMARANITA: &str = "betterend:small_amaranita_mushroom";

impl Level {
    pub(super) fn grow_end_adult(&mut self, seed: BlockState, pos: Pos) {
        let name = seed.block().name();
        if name == "betterend:lumecorn_seed" {
            self.grow_end_feature("betterend:lumecorn", pos);
        } else {
            self.grow_feature(|level, random| grow_adult(level, random, name, pos));
        }
    }

    fn grow_end_feature(&mut self, feature: &str, pos: Pos) -> bool {
        named_feature(feature).is_some_and(|feature| self.grow_feature(|level, random| grow_feature(level, random, feature, pos)))
    }

    /// `FeatureSaplingBlock.doGrowFeature`.
    pub(super) fn grow_end_sapling(&mut self, sapling: BlockState, pos: Pos) -> bool {
        let feature = match sapling.block().name() {
            "betterend:pythadendron_sapling" => "betterend:pythadendron_tree",
            name => name.trim_end_matches("_sapling"),
        };
        self.set_block(pos, BlockState::AIR, UPDATE_INVISIBLE);
        if !self.grow_end_feature(feature, pos) {
            self.set_block(pos, sapling, UPDATE_INVISIBLE);
            return false;
        }
        if self.block(pos).is_air() {
            self.send_block_updated(pos);
        }
        true
    }

    /// `SmallAmaranitaBlock.performBonemeal`: four of them in a square become a giant one.
    pub(super) fn grow_small_amaranita(&mut self, [x, y, z]: Pos) {
        let square = |[x, y, z]: Pos| [[x, y, z], [x, y, z + 1], [x + 1, y, z], [x + 1, y, z + 1]];
        let corners = (-1..2).flat_map(|dx| (-1..2).map(move |dz| [x + dx, y, z + dz]));
        let found = corners.map(square).find(|square| square.iter().all(|&pos| is(self.block(pos), SMALL_AMARANITA)));
        if let Some(square) = found
            && self.grow_end_feature("betterend:gigantic_amaranita", [x, y, z])
        {
            for pos in square {
                if is(self.block(pos), SMALL_AMARANITA) {
                    self.set_block(pos, BlockState::AIR, UPDATE_ALL);
                }
            }
        } else {
            self.grow_end_feature("betterend:large_amaranita", [x, y, z]);
        }
    }

    pub(super) fn grow_small_jellyshroom(&mut self, pos: Pos) {
        self.set_block(pos, BlockState::AIR, UPDATE_ALL);
        self.grow_end_feature("betterend:jellyshroom", pos);
    }
}
