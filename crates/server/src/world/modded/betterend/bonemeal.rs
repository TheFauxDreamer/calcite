//! BCLib's `BonemealAPI`: what bone meal does to the grounds of the End. Bare stone takes on the ground beside it, water
//! plants fill the water above End stone, and a mossy ground grows its own plants.

use std::sync::LazyLock;

use calcite_data::{BetterEndBlock, BlockState, BonemealRule, tags};
use calcite_random::RandomSource;
use calcite_worldgen::feature::named_feature;
use calcite_worldgen::feature::survive::can_survive;
use calcite_worldgen::feature::traits::is_liquid;

use super::super::super::Level;
use super::super::super::blocks::{Pos, UPDATE_ALL, named};
use super::super::super::interaction::has_tag;
use super::super::super::plants::{Fed, GROWTH_EVENT};
use super::{above, below};
use crate::modded::betterend::present;

const BLOCKS: &str = "minecraft:block";
/// Which grounds a tag of others spreads to.
const SPREADERS: [(&str, &str); 4] = [
    ("bclib:bonemeal/target/netherrack", "bclib:bonemeal/source/netherrack"),
    ("bclib:bonemeal/target/end_stone", "bclib:bonemeal/source/end_stone"),
    ("bclib:bonemeal/target/obsidian", "bclib:bonemeal/source/obsidian"),
    ("betterend:bonemeal/target/dragon_bone", "betterend:bonemeal/source/dragon_bone"),
];
const WATER_GRASS_TARGET: &str = "betterend:bonemeal/target/water_grass";
const WATER_GRASS: &str = "betterend:bonemeal/source/water_grass";
/// The grounds that grow a feature named after them.
const GROWING: [&str; 13] = [
    "end_moss",
    "rutiscus",
    "end_mycelium",
    "jungle_moss",
    "sangnum",
    "mossy_obsidian",
    "mossy_dragon_bone",
    "cave_moss",
    "chorus_nylium",
    "crystal_moss",
    "shadow_grass",
    "pink_moss",
    "amber_moss",
];
const GRASS_ATTEMPTS: i32 = 64;
const GRASS_REACH: i32 = 3;
const GRASS_SPREAD: f64 = 2.0;
/// `UPDATE_CLIENTS | UPDATE_KNOWN_SHAPE`.
const GRASS_FLAGS: u32 = 18;

/// Vanilla's own answer covers these two.
fn is_vanilla_nylium(state: BlockState) -> bool {
    matches!(state.block().name(), "minecraft:warped_nylium" | "minecraft:crimson_nylium")
}

fn cube([x, y, z]: Pos) -> impl Iterator<Item = Pos> {
    (-1..=1).flat_map(move |dz| (-1..=1).flat_map(move |dy| (-1..=1).map(move |dx| [x + dx, y + dy, z + dz])))
}

/// BCLib's `WeightedList.get` over entries of the same weight: it takes running totals off the roll, so the later ones
/// never come up.
fn pick_uneven<'t, T>(entries: &'t [T], random: &mut impl RandomSource) -> Option<&'t T> {
    if entries.is_empty() {
        return None;
    }
    let mut roll = random.next_float() * entries.len() as f32;
    for (index, entry) in entries.iter().enumerate() {
        let total = (index + 1) as f32;
        if roll <= total {
            return Some(entry);
        }
        roll -= total;
    }
    None
}

impl Level {
    /// The two `BoneMealItemMixin`s: a creative player's bone meal turns the ground or grows a sapling at once, without
    /// vanilla's particles. `None` leaves the click to vanilla. Whether something grew says that it can be heard.
    pub fn fertilize_in_creative(&mut self, pos: Pos) -> Option<bool> {
        if self.run_end_spreaders(pos) != Fed::Refused {
            return Some(false);
        }
        let state = self.block(pos);
        if state.block().bonemeal_rule() != BonemealRule::BetterEnd(BetterEndBlock::FeatureSaplingBlock) {
            return None;
        }
        let grown = self.grow_end_sapling(state, pos);
        if grown {
            self.level_event(GROWTH_EVENT, pos, 0);
        }
        Some(grown)
    }

    /// `BonemealAPI.runSpreaders`, which comes before the block's own answer.
    pub(in crate::world) fn run_end_spreaders(&mut self, pos: Pos) -> Fed {
        if !present() {
            return Fed::Refused;
        }
        let state = self.block(pos);
        let over = self.block(above(pos));
        if has_tag(state, WATER_GRASS_TARGET) && over.block() == *WATER {
            return if self.spread_water_grass(pos) { Fed::Used } else { Fed::Kept };
        }
        if !over.is_air() {
            return Fed::Refused;
        }
        if let Some((_, source)) = SPREADERS.iter().find(|(target, _)| has_tag(state, target))
            && self.spread_ground(source, pos)
        {
            return Fed::Used;
        }
        let Some(name) = state.block().name().strip_prefix("betterend:").filter(|name| GROWING.contains(name)) else {
            return Fed::Refused;
        };
        if let Some(feature) = named_feature(&format!("betterend:bonemeal_{name}")) {
            self.place_configured(feature, above(pos));
        }
        Fed::Used
    }

    /// `BlockSpreader`: one of the grounds around, the more of it the likelier.
    fn spread_ground(&mut self, source: &str, pos: Pos) -> bool {
        let around: Vec<BlockState> = cube(pos).map(|at| self.block(at)).filter(|&state| has_tag(state, source)).collect();
        if around.iter().all(|&state| is_vanilla_nylium(state)) {
            return false;
        }
        let mut kinds: Vec<BlockState> = Vec::new();
        for &state in &around {
            if !kinds.contains(&state) {
                kinds.push(state);
            }
        }
        let mut roll = self.random.next_int_bounded(around.len() as i32);
        let picked = kinds.into_iter().find(|kind| {
            roll -= around.iter().filter(|state| *state == kind).count() as i32;
            roll < 0
        });
        self.set_block(pos, picked.expect("the roll is below the total"), UPDATE_ALL);
        true
    }

    fn spread_water_grass(&mut self, [x, y, z]: Pos) -> bool {
        let grasses = tags().get(BLOCKS, WATER_GRASS).unwrap_or_default().to_vec();
        let mut spread = false;
        for _ in 0..GRASS_ATTEMPTS {
            let x = (f64::from(x) + self.random.next_gaussian() * GRASS_SPREAD) as i32;
            let z = (f64::from(z) + self.random.next_gaussian() * GRASS_SPREAD) as i32;
            let bed = (y - GRASS_REACH..=y + GRASS_REACH).rev().map(|y| [x, y, z]).find(|&at| is_liquid(self.block(at)) && !is_liquid(self.block(below(at))));
            let Some(at) = bed else {
                continue;
            };
            let Some(grass) = pick_uneven(&grasses, &mut *self.random).and_then(|&id| calcite_data::Block::from_id(id as u16)) else {
                continue;
            };
            if can_survive(grass.default_state(), self, at) {
                self.set_block(at, grass.default_state(), GRASS_FLAGS);
                spread = true;
            }
        }
        spread
    }
}

static WATER: LazyLock<calcite_data::Block> = LazyLock::new(|| named("minecraft:water"));

#[cfg(test)]
mod tests {
    use calcite_random::LegacyRandom;

    use super::*;

    #[test]
    fn later_entries_of_an_uneven_list_never_come_up() {
        let mut random = LegacyRandom::new(7);
        let mut seen = [0; 6];
        for _ in 0..2000 {
            seen[*pick_uneven(&[0, 1, 2, 3, 4, 5], &mut random).expect("the list has entries")] += 1;
        }
        assert!(seen[0] > 0 && seen[1] > seen[0] && seen[2] > seen[1], "{seen:?}");
        assert_eq!(seen[3..], [0, 0, 0]);
    }
}
