use calcite_data::BlockState;
use calcite_random::{PositionalRandomFactory, RandomSource};

use crate::biome::Biome;
use crate::definition::{ConditionDef, ConditionId, RuleDef, material_rules};
use crate::material::context::Context;
use crate::material::program::Op;
use crate::mth::map_f64;
use crate::seeding::AnyRandom;
use crate::material::wover::ROUGHNESS;
use crate::temperature::warm_enough_to_rain;

impl Context<'_, '_> {
    pub(crate) fn apply_span(&mut self) -> (Option<BlockState>, i32) {
        self.pending_ores.clear();
        let (program, biome_bottom) = self.biome_run();
        let mut low = self.bottom_y.max(biome_bottom);
        let programs = std::mem::take(&mut self.programs);
        let block = self.run(&programs[program].1, programs[program].0, &mut low);
        self.programs = programs;
        for at in 0..self.pending_ores.len() {
            let slot = self.pending_ores[at];
            if let Some(y) = self.highest_ore_in(slot, [low, self.block_y - 1]) {
                low = y + 1;
            }
        }
        (block, low)
    }

    fn run(&mut self, program: &[Op], biome: Biome, low: &mut i32) -> Option<BlockState> {
        let mut at = 0;
        while let Some(&op) = program.get(at) {
            at += 1;
            match op {
                Op::Block(state) => return Some(state),
                Op::Bandlands => {
                    *low = self.block_y;
                    return Some(self.system.band(self.block_x, self.block_y, self.block_z));
                }
                Op::OreVein(def) => {
                    if let Some(state) = self.ore_vein(def, low) {
                        return Some(state);
                    }
                }
                Op::Jump(target) => at = target as usize,
                Op::Switch { rule, len } => {
                    *low = self.block_y;
                    let RuleDef::Switch { selector, .. } = &material_rules()[usize::from(rule)] else {
                        panic!("a switch is written for a switch rule");
                    };
                    at += (selector.select(self).max(0) as u32 % len) as usize;
                }
                Op::Test { condition, wanted, otherwise } => {
                    if self.test(condition, biome, low) != wanted {
                        at = otherwise as usize;
                    }
                }
            }
        }
        None
    }

    fn ore_vein(&mut self, def: u16, low: &mut i32) -> Option<BlockState> {
        let system = self.system;
        let slot = system.ore_vein(def);
        let vein = &system.ore_veins[slot];
        let density = self.ore_density(slot, 0);
        if density <= 0.0 {
            self.pending_ores.push(slot);
            return None;
        }
        *low = self.block_y;
        let mut random = system.ore_random.at(self.block_x, self.block_y, self.block_z);
        if random.next_float() > density {
            return None;
        }
        let richness = self.ore_density(slot, 1);
        if random.next_float() < richness && self.sample(vein.filler_gap) < 0.0 {
            Some(if random.next_float() < vein.raw_ore_chance { vein.raw_ore } else { vein.ore })
        } else {
            Some(vein.filler)
        }
    }

    fn roughness_random(&mut self, condition: ConditionId) -> &mut AnyRandom {
        let index = self.roughness.iter().position(|(known, _)| *known == condition).unwrap_or_else(|| {
            let factory = self.system.roughness_random.as_ref().expect("every reachable rough noise is prepared");
            self.roughness.push((condition, factory.from_hash_of(ROUGHNESS)));
            self.roughness.len() - 1
        });
        &mut self.roughness[index].1
    }

    fn test(&mut self, condition: ConditionId, biome: Biome, low: &mut i32) -> bool {
        let y = self.block_y;
        let (value, holds_down_to) = match &self.conditions[usize::from(condition)] {
            ConditionDef::NoiseThreshold { noise, min, max, is_3d } => {
                let value = self.noise(*noise, *is_3d);
                (value >= *min && value <= *max, if *is_3d { y } else { i32::MIN })
            }
            ConditionDef::Threshold(threshold) => {
                (threshold.holds([self.block_x, y, self.block_z]), if threshold.is_3d { y } else { i32::MIN })
            }
            ConditionDef::RoughNoise { noise, min, max, roughness } => {
                let value = self.noise(*noise, true) + f64::from(roughness.sample(self.roughness_random(condition)));
                (value >= *min && value <= *max, y)
            }
            ConditionDef::VerticalGradient { true_at_and_below, false_at_and_above, .. } => {
                let true_at = self.resolve(*true_at_and_below);
                let false_at = self.resolve(*false_at_and_above);
                if y <= true_at {
                    (true, i32::MIN)
                } else if y >= false_at {
                    (false, false_at)
                } else {
                    self.gradient(condition, [true_at, false_at])
                }
            }
            ConditionDef::YAbove { anchor, surface_depth_multiplier, add_stone_depth } => {
                let threshold = self.resolve(*anchor) + self.surface_depth * surface_depth_multiplier;
                rising(y, *add_stone_depth, self.stone_above, threshold)
            }
            ConditionDef::Water { offset, surface_depth_multiplier, add_stone_depth } => {
                if self.water_height == i32::MIN {
                    (true, i32::MIN)
                } else {
                    let threshold = self.water_height + offset + self.surface_depth * surface_depth_multiplier;
                    rising(y, *add_stone_depth, self.stone_above, threshold)
                }
            }
            ConditionDef::StoneDepth { offset, add_surface_depth, secondary_depth_range, ceiling } => {
                let surface_depth = if *add_surface_depth { self.surface_depth } else { 0 };
                let secondary = if *secondary_depth_range == 0 {
                    0
                } else {
                    map_f64(self.surface_secondary(), -1.0, 1.0, 0.0, f64::from(*secondary_depth_range)) as i32
                };
                let limit = 1 + offset + surface_depth + secondary;
                if *ceiling {
                    let value = self.stone_below <= limit;
                    (value, if value { i32::MIN } else { y - self.stone_below + limit + 1 })
                } else {
                    let value = self.stone_above <= limit;
                    (value, if value { y - (limit - self.stone_above) } else { i32::MIN })
                }
            }
            ConditionDef::Biome(_) | ConditionDef::Not(_) => unreachable!("a program is written for one biome"),
            ConditionDef::Hole => (self.surface_depth <= 0, i32::MIN),
            ConditionDef::Temperature => {
                let position = [self.block_x, y, self.block_z];
                (!warm_enough_to_rain(biome, position, self.system.sea_level), y)
            }
            ConditionDef::Steep => (self.gradient_x <= -4 || self.gradient_z >= 4, i32::MIN),
            ConditionDef::AbovePreliminarySurface => {
                let level = self.min_surface_level();
                let value = y >= level;
                (value, if value { level } else { i32::MIN })
            }
        };
        *low = (*low).max(holds_down_to);
        value
    }
}

fn rising(y: i32, add_stone_depth: bool, stone_above: i32, threshold: i32) -> (bool, i32) {
    if add_stone_depth {
        return (y + stone_above >= threshold, i32::MIN);
    }
    let value = y >= threshold;
    (value, if value { threshold } else { i32::MIN })
}
