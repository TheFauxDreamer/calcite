use std::sync::LazyLock;

use calcite_data::{AfterBreakRule, BlockState, Direction, ExplosionRule};
use calcite_items::ItemStack;
use calcite_random::{LegacyRandom, RandomSource, shuffle};

use super::{Blast, BlockInteraction, Cause};
use crate::world::Level;
use crate::world::block_entities::ReleaseStatus;
use crate::world::blocks::{Pos, UPDATE_ALL};
use crate::world::drops::{after_break_experience, center};
use crate::world::interaction::Effect;
use crate::world::tnt::Primed;

const MAX_COMBINED_STACK: i32 = 16;
static RELEASERS: LazyLock<Vec<usize>> = LazyLock::new(|| {
    ["minecraft:tnt", "minecraft:creeper", "minecraft:wither_skull", "minecraft:wither", "minecraft:tnt_minecart"]
        .iter()
        .filter_map(|name| calcite_data::entity_type_id(name))
        .collect()
});
const FIRE_CHANCE: i32 = 3;

pub struct BlastRules {
    pub tnt_explodes: bool,
    pub block_drops: bool,
}

pub trait BlastSpawns {
    fn award(&mut self, random: &mut LegacyRandom, level: &Level, position: [f64; 3], amount: i32);

    fn prime(&mut self, level: &mut Level, primed: Primed);
}

struct Collected {
    pos: Pos,
    stack: ItemStack,
}

#[derive(Default)]
pub struct BlastDrops {
    collected: Vec<Collected>,
}

fn add_or_append(drops: &mut BlastDrops, mut stack: ItemStack, pos: Pos) {
    let collected = &mut drops.collected;
    for collector in collected.iter_mut() {
        if collector.stack.mergable_with(&stack) {
            collector.stack = collector.stack.merged_from(&mut stack, MAX_COMBINED_STACK);
        }
        if stack.is_empty() {
            return;
        }
    }
    collected.push(Collected { pos, stack });
}

impl Level {
    pub fn shuffle_blast(&mut self, positions: &mut [Pos]) {
        shuffle(positions, &mut self.random);
    }

    pub fn pop_blast_drops(&mut self, drops: BlastDrops) {
        for Collected { pos, stack } in drops.collected {
            self.pop_resource(pos, stack);
        }
    }

    fn award_blast_experience(&mut self, spawns: &mut dyn BlastSpawns, pos: Pos, amount: i32) {
        let mut random = std::mem::replace(&mut *self.random, LegacyRandom::new(0));
        spawns.award(&mut random, self, center(pos), amount);
        *self.random = random;
    }

    pub fn explosion_hit(&mut self, pos: Pos, blast: &Blast, rules: &BlastRules, drops: &mut BlastDrops, spawns: &mut dyn BlastSpawns) {
        let state = self.block(pos);
        if state.is_air() {
            return;
        }
        let rule = state.block().explosion_rule();
        let hive = rule == ExplosionRule::Beehive;
        if blast.interaction == BlockInteraction::TriggerBlock {
            if blast.triggers_blocks {
                self.trigger_by_explosion(pos, state);
            }
            if hive {
                self.queue_effect(Effect::AngerBees(pos));
            }
            return;
        }
        let block = state.block();
        if rule == ExplosionRule::CreakingHeart
            && let Some(amount) = self.creaking_heart_blasted(state, pos, blast.player_gathers)
            && rules.block_drops
        {
            self.award_blast_experience(spawns, pos, amount);
        }
        let tnt = rule == ExplosionRule::Tnt;
        if !tnt {
            if matches!(blast.cause, Some(Cause::Player(_))) {
                let amount = after_break_experience(block.after_break_rule(), &mut self.random);
                if amount > 0 && rules.block_drops {
                    self.award_blast_experience(spawns, pos, amount);
                }
            }
            if block.after_break_rule() == AfterBreakRule::Infestation {
                self.queue_effect(Effect::Infest(pos));
            }
            if block.after_break_rule() == AfterBreakRule::ChestMimic {
                self.reveal_mimic(state, pos);
            }
            if hive && blast.source_kind.is_some_and(|kind| RELEASERS.contains(&kind)) {
                self.release_hive(pos, state, ReleaseStatus::Emergency, None);
            }
            let radius = (blast.interaction == BlockInteraction::DestroyWithDecay).then_some(blast.radius);
            for stack in self.explosion_loot(state, pos, blast.loot_breaker(), radius) {
                add_or_append(drops, stack, pos);
            }
        }
        if block.player_destroy_rule() == calcite_data::PlayerDestroyRule::AetherBerryBush {
            self.leave_berry_bush_stem(state, pos);
        } else {
            self.set_block(pos, BlockState::AIR, UPDATE_ALL);
        }
        if tnt && rules.tnt_explodes {
            let primed = self.exploded_tnt(pos, blast.cause.map(Cause::uuid));
            spawns.prime(self, primed);
        }
        if hive {
            self.queue_effect(Effect::AngerBees(pos));
        }
    }

    pub fn explosion_fire(&mut self, positions: &[Pos]) {
        for &pos in positions {
            if self.random.next_int_bounded(FIRE_CHANCE) == 0
                && self.block(pos).is_air()
                && self.block(Direction::Down.relative(pos)).is_solid_render()
            {
                let fire = self.fire_state(pos);
                self.set_block(pos, fire, UPDATE_ALL);
            }
        }
    }
}
