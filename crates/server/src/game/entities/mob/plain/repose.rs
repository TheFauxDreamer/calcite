use calcite_data::tag_generation;

use super::super::tick::settle;
use super::super::{MobState, mob_mut, state};
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::play::body::Stance;
use crate::physics::Dimensions;
use crate::world::Level;
use crate::world::recall::{Moment, Trace};

const ATTEMPTS: u8 = 3;
const PATIENCE: u8 = 43;

pub(in crate::game::entities::mob) enum Rest {
    Loose(u8),
    Held(Box<Repose>),
}

impl Default for Rest {
    fn default() -> Rest {
        Rest::Loose(0)
    }
}

type Edges = ([u64; 2], [u64; 2]);

struct Posture {
    stance: Stance,
    data: u32,
    attributes: u32,
    tags: u64,
    edges: Edges,
    raining: bool,
}

fn attributes_revision(entity: &Entity) -> u32 {
    state(entity).map_or(0, |mob| mob.living.attributes.revision())
}

fn edges(level: &Level) -> Edges {
    let (low, high) = level.border.edges();
    (low.map(f64::to_bits), high.map(f64::to_bits))
}

impl Posture {
    fn of(entity: &Entity, level: &Level) -> Posture {
        Posture {
            stance: Stance::of(&entity.body),
            data: entity.data.version(),
            attributes: attributes_revision(entity),
            tags: tag_generation(),
            edges: edges(level),
            raining: level.weather.is_raining(),
        }
    }

    fn holds(&self, entity: &Entity, level: &Level) -> bool {
        self.data == entity.data.version()
            && self.attributes == attributes_revision(entity)
            && self.stance.holds(&entity.body)
            && self.tags == tag_generation()
            && self.edges == edges(level)
            && self.raining == level.weather.is_raining()
    }
}

pub(super) struct Repose {
    posture: Posture,
    moment: Moment,
    traces: [Trace; 2],
    pub size: Dimensions,
}

#[derive(Clone, Copy)]
pub(super) enum Half {
    Ground,
    Motion,
}

impl Repose {
    pub(super) fn holds(&mut self, entity: &Entity, level: &Level) -> bool {
        calm(entity, level) && self.posture.holds(entity, level) && level.undisturbed(&mut self.moment, &self.traces)
    }

    pub(super) fn replay(&self, half: Half, level: &Level) {
        level.replay(&self.traces[half as usize]);
    }
}

fn calm(entity: &Entity, level: &Level) -> bool {
    entity.last_known_position == Some(entity.body.position)
        && entity.body.stands_settled()
        && entity.body.delta.map(|axis| settle(axis).to_bits()) == entity.body.delta.map(f64::to_bits)
        && entity.fire_ticks == 0
        && !entity.in_powder_snow
        && entity.wetness.contact.is_clear()
        && !level.watches_block_intersections()
}

pub(super) enum Stage {
    Held(Box<Repose>),
    Arming { repose: Box<Repose>, attempts: u8, sound: bool },
    Waiting(u8),
    Moving,
}

impl Stage {
    pub(super) fn of(entity: &mut Entity, level: &Level) -> Stage {
        let rest = std::mem::take(&mut mob_mut(&mut entity.behavior).habits.rest);
        let attempts = match rest {
            Rest::Held(mut repose) => {
                if repose.holds(entity, level) {
                    return Stage::Held(repose);
                }
                0
            }
            Rest::Loose(attempts) => attempts,
        };
        if !calm(entity, level) {
            return Stage::Moving;
        }
        if attempts >= ATTEMPTS {
            return Stage::Waiting(if attempts >= PATIENCE { 0 } else { attempts + 1 });
        }
        let repose = Repose { posture: Posture::of(entity, level), moment: level.moment(), traces: [Trace::default(); 2], size: entity.size() };
        Stage::Arming { repose: Box::new(repose), attempts, sound: true }
    }

    pub(super) fn remembers(&self) -> bool {
        matches!(self, Stage::Waiting(_))
    }

    pub(super) fn size(&self, entity: &Entity) -> Dimensions {
        match self {
            Stage::Held(repose) | Stage::Arming { repose, .. } => repose.size,
            Stage::Waiting(_) | Stage::Moving => entity.size(),
        }
    }

    pub(super) fn go_on(self, entity: &Entity, level: &Level, still: bool) -> Stage {
        match self {
            Stage::Held(repose) if still && repose.posture.holds(entity, level) => Stage::Held(repose),
            Stage::Arming { repose, attempts, sound } if still => Stage::Arming { repose, attempts, sound },
            Stage::Waiting(attempts) if still => Stage::Waiting(attempts),
            _ => Stage::Moving,
        }
    }

    pub(super) fn run(&mut self, half: Half, entity: &mut Entity, level: &Level, effects: &mut Vec<Effect>, act: impl FnOnce(&mut Entity, &mut Vec<Effect>) -> bool) {
        match self {
            Stage::Held(repose) => repose.replay(half, level),
            Stage::Arming { repose, sound, .. } => {
                let (random, known) = (entity.random.state(), effects.len());
                let (harmless, trace) = level.chunk_reads.traced(|| act(entity, effects));
                *sound &= harmless && trace.exact() && effects.len() == known && entity.random.state() == random && repose.posture.holds(entity, level);
                repose.traces[half as usize] = trace;
            }
            Stage::Waiting(_) | Stage::Moving => {
                act(entity, effects);
            }
        }
    }

    pub(super) fn settle(self, entity: &mut Entity) {
        let rest = match self {
            Stage::Held(repose) => Rest::Held(repose),
            Stage::Arming { repose, sound: true, .. } if entity.body.is_undisturbed() && entity.fire_ticks == 0 && !entity.in_powder_snow => {
                entity.body.forget_memos();
                Rest::Held(repose)
            }
            Stage::Arming { attempts, .. } => Rest::Loose(attempts + 1),
            Stage::Waiting(attempts) => Rest::Loose(attempts),
            Stage::Moving => Rest::Loose(0),
        };
        let mob: &mut MobState = mob_mut(&mut entity.behavior);
        mob.habits.rest = rest;
    }
}
