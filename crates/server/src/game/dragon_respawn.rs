use calcite_worldgen::feature::{spike_height, spikes_for};

use super::Game;
use super::entities::{Entity, SILENT};
use super::explosion::{Explosion, Interaction, Source};
use crate::world::dragon_fight::RespawnStage;
use crate::world::explosion::Calculator;

const BEAM_CENTER: [i32; 3] = [0, 128, 0];
const SUMMON_EVENT: i32 = 3001;
const PREPARE_TICKS: i32 = 100;
const PILLAR_INTERVAL: i32 = 40;
const PILLAR_CLEARING: i32 = 10;
const PILLAR_BLAST: f32 = 5.0;
const SPIKE_BASE: i32 = 45;
const SUMMON_TICKS: i32 = 100;
const SUMMON_RUMBLE: i32 = 80;
const SUMMON_WARMUP: i32 = 5;
const CRYSTAL_BLAST: f32 = 6.0;

fn crystal_blast(entity: &Entity) -> Explosion {
    Explosion {
        center: entity.body.position,
        radius: CRYSTAL_BLAST,
        fire: false,
        interaction: Interaction::Inert,
        calculator: Calculator::Default,
        source: Some(Source::of(entity)),
        owner: None,
        silent: entity.data.boolean(SILENT),
        damage: None,
        wind: None,
        shaped: None,
    }
}

impl Game {
    pub(super) fn tick_respawn_stage(&mut self, level: usize, stage: RespawnStage, crystals: &[i32], time: i32) {
        match stage {
            RespawnStage::Start => {
                self.aim_crystals(level, crystals, Some(BEAM_CENTER));
                self.set_respawn_stage(level, RespawnStage::PreparingToSummonPillars);
            }
            RespawnStage::PreparingToSummonPillars => {
                if time >= PREPARE_TICKS {
                    self.set_respawn_stage(level, RespawnStage::SummoningPillars);
                } else if time == 0 || time == 50 || time == 51 || time == 52 || time >= 95 {
                    self.summon_event(level);
                }
            }
            RespawnStage::SummoningPillars => self.summon_pillars(level, crystals, time),
            RespawnStage::SummoningDragon => self.summon_dragon(level, crystals, time),
            RespawnStage::End => {}
        }
    }

    fn aim_crystals(&mut self, level: usize, crystals: &[i32], target: Option<[i32; 3]>) {
        for &crystal in crystals {
            self.aim_crystal(level, crystal, target);
        }
    }

    fn summon_event(&mut self, level: usize) {
        self.shared.world.levels[level].level_event(SUMMON_EVENT, BEAM_CENTER, 0);
        self.send_level_events(level);
    }

    fn summon_pillars(&mut self, level: usize, crystals: &[i32], time: i32) {
        let start = time % PILLAR_INTERVAL == 0;
        let end = time % PILLAR_INTERVAL == PILLAR_INTERVAL - 1;
        if !start && !end {
            return;
        }
        let spikes = spikes_for(self.shared.world.levels[level].world_seed);
        let Some(spike) = spikes.get((time / PILLAR_INTERVAL) as usize) else {
            if start {
                self.set_respawn_stage(level, RespawnStage::SummoningDragon);
            }
            return;
        };
        if start {
            self.aim_crystals(level, crystals, Some([spike.x, spike_height(spike) + 1, spike.z]));
            return;
        }
        let middle = spike_height(spike);
        let place = &mut self.shared.world.levels[level];
        for z in spike.z - PILLAR_CLEARING..=spike.z + PILLAR_CLEARING {
            for y in middle - PILLAR_CLEARING..=middle + PILLAR_CLEARING {
                for x in spike.x - PILLAR_CLEARING..=spike.x + PILLAR_CLEARING {
                    place.remove_block([x, y, z]);
                }
            }
        }
        self.send_level_events(level);
        let center = [f64::from(spike.x as f32 + 0.5), f64::from(middle), f64::from(spike.z as f32 + 0.5)];
        self.explode(level, Explosion { center, radius: PILLAR_BLAST, fire: false, interaction: Interaction::Block, calculator: Calculator::Default, source: None, owner: None, silent: false, damage: None, wind: None, shaped: None });
        self.shared.world.levels[level].place_respawn_spike(spike, [spike.x, SPIKE_BASE, spike.z], BEAM_CENTER);
        self.send_level_events(level);
    }

    fn summon_dragon(&mut self, level: usize, crystals: &[i32], time: i32) {
        if time >= SUMMON_TICKS {
            self.set_respawn_stage(level, RespawnStage::End);
            self.reset_spike_crystals(level);
            let blasts: Vec<(i32, Explosion)> = crystals
                .iter()
                .filter_map(|&crystal| self.entities[level].get(crystal).map(|entity| (crystal, crystal_blast(entity))))
                .collect();
            for (crystal, blast) in blasts {
                self.aim_crystal(level, crystal, None);
                self.explode(level, blast);
                if self.entities[level].get(crystal).is_some() {
                    self.discard_entity(level, crystal);
                }
            }
        } else if time >= SUMMON_RUMBLE {
            self.summon_event(level);
        } else if time == 0 {
            self.aim_crystals(level, crystals, Some(BEAM_CENTER));
        } else if time < SUMMON_WARMUP {
            self.summon_event(level);
        }
    }
}
