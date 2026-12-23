use calcite_data::damage_type_ids::{INDIRECT_MAGIC, MAGIC};
use calcite_nbt::Tag;

use super::data::SynchedData;
use super::entity::{Behavior, Entity};
use super::load_codecs::uuid;
use super::owners::Owner;
use super::tick::Effect;
use super::{Member, mob};
use crate::game::Game;
use crate::game::play::DamageSource;
use crate::game::value_input::Input;
use crate::physics::Aabb;
use crate::world::World;

pub const EVOKER_FANGS: &str = "minecraft:evoker_fangs";
const LIFE: i32 = 22;
const BITE_AT: i32 = -8;
const SPIKE_EVENT: u8 = 4;
const BITE_REACH: [f64; 3] = [0.2, 0.0, 0.2];
const BITE_DAMAGE: f32 = 6.0;
const WARMUP: &str = "Warmup";
const OWNER: &str = "Owner";

pub struct FangsState {
    pub warmup: i32,
    sent_spike: bool,
    life: i32,
    pub owner: Option<u128>,
}

pub struct Bite {
    pub area: Aabb,
    pub owner: Option<u128>,
}

impl FangsState {
    pub fn new() -> (FangsState, SynchedData) {
        (FangsState { warmup: 0, sent_spike: false, life: LIFE, owner: None }, SynchedData::base())
    }

    pub fn load(&mut self, input: &mut Input) {
        self.warmup = input.int_or(WARMUP, 0);
        self.owner = input.read(OWNER, uuid);
    }

    pub fn save(&self, put: &mut impl FnMut(&str, Tag)) {
        put(WARMUP, Tag::Int(self.warmup));
        if let Some(owner) = self.owner {
            put(OWNER, Tag::from_uuid(owner));
        }
    }
}

fn state(entity: &mut Entity) -> &mut FangsState {
    match &mut entity.behavior {
        Behavior::Fangs(fangs) => fangs,
        _ => unreachable!("only evoker fangs tick as fangs"),
    }
}

pub fn tick(entity: &mut Entity, world: &World, level: usize) -> Vec<Effect> {
    let mut effects = Vec::new();
    entity.base_tick(&world.levels[level], &mut effects);
    let area = entity.bounding_box().inflate(BITE_REACH);
    let id = entity.id;
    let fangs = state(entity);
    fangs.warmup -= 1;
    if fangs.warmup >= 0 {
        return effects;
    }
    if fangs.warmup == BITE_AT {
        effects.push(Effect::FangBite(Box::new(Bite { area, owner: fangs.owner })));
    }
    if !fangs.sent_spike {
        effects.push(Effect::EventOf(id, SPIKE_EVENT));
        fangs.sent_spike = true;
    }
    fangs.life -= 1;
    if fangs.life < 0 {
        entity.removed = true;
        effects.push(Effect::Discard);
    }
    effects
}

impl Game {
    pub(super) fn living_member(&self, level: usize, member: Member, area: &Aabb) -> Option<u128> {
        match member {
            Member::Player(connection) => self
                .player(connection)
                .filter(|player| player.is_alive() && !player.is_spectator() && player.bounding_box(&self.shared).intersects(area))
                .map(|player| player.uuid()),
            Member::Entity(id) => self.entities[level]
                .get(id)
                .filter(|entity| mob::state(entity).is_some() && !entity.invulnerable && mob::health(&entity.data) > 0.0 && entity.bounding_box().intersects(area))
                .map(|entity| entity.uuid),
        }
    }

    pub(super) fn fang_bite(&mut self, level: usize, fangs: i32, bite: &Bite) {
        let members = self.entities[level].members_near(&bite.area);
        let owner = bite.owner.and_then(|uuid| match self.projectile_owner(level, uuid) {
            Owner::Player(connection) => Some((uuid, self.player(connection)?.level_index(), Member::Player(connection))),
            Owner::Living(owner_level, id) => Some((uuid, owner_level, Member::Entity(id))),
            Owner::Other | Owner::Gone => None,
        });
        for member in members {
            let Some(uuid) = self.living_member(level, member, &bite.area) else {
                continue;
            };
            if owner.is_some_and(|(owner, _, _)| owner == uuid) {
                continue;
            }
            let source = match owner {
                None => DamageSource::of(MAGIC.get()),
                Some((owner_uuid, owner_level, caster)) => {
                    if self.allied_across((owner_level, caster), (level, member)) {
                        continue;
                    }
                    let direct = self.entities[level].get(fangs).and_then(|entity| self.culprit_of(level, entity.uuid));
                    let (Some(direct), Some(causing)) = (direct, self.culprit_of(owner_level, owner_uuid)) else {
                        continue;
                    };
                    DamageSource { kind: INDIRECT_MAGIC.get(), causing: Some(causing), direct: Some(direct), position: None, projectile_motion: None, burning_arrow: None }
                }
            };
            if self.hurt_member(level, member, &source, BITE_DAMAGE) && owner.is_some() {
                self.post_attack_effects(level, member, &source);
            }
        }
    }
}
