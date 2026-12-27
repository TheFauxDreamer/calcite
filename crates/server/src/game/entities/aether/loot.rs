//! `SpawnXP`, `SpawnTNT` and `WhirlwindSpawnEntity`: what the Aether's loot functions do, once the loot is rolled.

use calcite_loot::LootEffect;
use calcite_random::RandomSource;

use super::super::create_entity;
use super::super::tnt::TNT_PRESENT;
use crate::game::Game;


impl Game {
    pub(in crate::game) fn do_loot_effects(&mut self, level: usize) {
        for (origin, effect) in self.shared.world.levels[level].loot.deeds.take() {
            match effect {
                LootEffect::Experience => {
                    let amount = (4.0 * self.shared.world.levels[level].random.next_double() + 6.0) as i32;
                    self.award_experience(level, (origin, [0.0; 3]), amount);
                }
                LootEffect::TntPresent => self.spawn_tnt_present(level, origin),
                LootEffect::Entities { kinds, count } => self.spawn_from_whirlwind(level, origin, &kinds, count),
            }
        }
    }

    fn spawn_tnt_present(&mut self, level: usize, origin: [f64; 3]) {
        let Some(mut entity) = calcite_data::entity_type_id(TNT_PRESENT).and_then(|kind| create_entity(kind, self.shared.next_entity_id())) else {
            return;
        };
        let turn = self.shared.world.levels[level].random.next_double();
        super::super::tnt::prime_present(&mut entity, origin, turn);
        self.spawn_entity(level, entity);
        let seed = self.shared.world.levels[level].random.next_long();
        self.play_primed_sound(level, origin, seed);
    }

    fn spawn_from_whirlwind(&mut self, level: usize, [x, y, z]: [f64; 3], kinds: &[u32], (min, max): (i32, i32)) {
        let mut spawned = 0;
        loop {
            let random = &mut self.shared.world.levels[level].random;
            let count = if min == max { min } else { random.next_int_bounded(max - min + 1) + min };
            if spawned >= count || kinds.is_empty() {
                return;
            }
            spawned += 1;
            let kind = kinds[random.next_int_bounded(kinds.len() as i32) as usize];
            let (yaw, push_x, push_z) = (random.next_float() * 360.0, random.next_double() - random.next_double(), random.next_double() - random.next_double());
            let Some(mut entity) = create_entity(kind as usize, self.shared.next_entity_id()) else {
                continue;
            };
            entity.body.position = [x, y + 0.5, z];
            entity.body.rotation = [yaw, 0.0];
            let [_, fall, _] = entity.body.delta;
            entity.body.delta = [push_x * 0.125, fall, push_z * 0.125];
            self.spawn_entity(level, entity);
        }
    }
}
