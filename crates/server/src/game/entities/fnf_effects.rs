//! What Friends & Foes' entities do to others: an iceologer's spells, and its ice chunk landing.

use calcite_data::damage_type_ids::{INDIRECT_MAGIC, MAGIC};
use calcite_protocol::play::EntityValue;

use super::data::TICKS_FROZEN;
use super::entity::Behavior;
use super::mob::friendsandfoes::{FnfEffect, FnfEntity, ice_chunk, illusioner};
use super::owners::Owner;
use super::{Member, create_entity, mob};
use crate::game::Game;
use crate::game::play::DamageSource;

impl Game {
    pub(in crate::game) fn fnf_effect(&mut self, level: usize, id: i32, effect: FnfEffect) {
        match effect {
            FnfEffect::SummonIceChunk { target } => self.summon_ice_chunk(level, id, target),
            FnfEffect::Freeze { target, ticks } => {
                if let Some(member) = self.entities[level].member(target)
                    && self.member_alive(level, member)
                {
                    self.freeze_member(level, member, ticks);
                }
            }
            FnfEffect::IceChunkHit(hit) => self.ice_chunk_hit(level, id, &hit),
            FnfEffect::Illusion(at) => self.spawn_illusion(level, &at),
            FnfEffect::ShieldRetort { target } => self.shield_retort(level, id, target),
            FnfEffect::WildfireRunAway { from } => {
                let random = &mut *self.shared.world.levels[level].random;
                if let Some(entity) = self.entities[level].get_mut(id) {
                    super::mob::friendsandfoes::wildfire_brain::run_away(entity, random, from);
                }
            }
            FnfEffect::SummonBlaze { at, target } => self.summon_blaze(level, id, at, target),
            FnfEffect::SpringZombieTrap(spring) => self.spring_zombie_trap(level, id, &spring),
            FnfEffect::HarvestHive => self.harvest_hive(level, id),
            FnfEffect::BlazeDied { wildfire } => {
                if let Some(entity) = self.entities[level].entity_with_uuid(wildfire).and_then(|found| self.entities[level].get_mut(found)) {
                    super::mob::friendsandfoes::wildfire::blaze_died(entity);
                }
            }
        }
    }

    /// `BeekeeperWorkTask.useWorkstation`: a full hive at the beekeeper's job site is emptied, with the shearing sound
    /// at the block's corner and the honeycomb shears would get.
    fn harvest_hive(&mut self, level: usize, id: i32) {
        const SHEAR_SOUND: &str = "minecraft:block.beehive.shear";
        let job_site = self.entities[level]
            .get(id)
            .and_then(mob::state)
            .and_then(|mob| mob.thinker.as_deref())
            .and_then(|thinker| thinker.mind.memories.get(calcite_ai::brain::keys::JOB_SITE).map(|site| site.pos));
        let Some(pos) = job_site else {
            return;
        };
        let Some(state) = self.shared.world.levels[level].empty_hive_for_beekeeper(pos) else {
            return;
        };
        let step = crate::game::play::body::Footstep { sound: crate::game::sounds::sound_id(SHEAR_SOUND).into(), volume: 1.0, pitch: 1.0, position: pos.map(f64::from) };
        self.play_footstep(level, &step, crate::game::sounds::NEUTRAL, None);
        self.shared.world.levels[level].drop_honeycomb_for_beekeeper(state, pos);
        self.send_level_events(level);
    }

    /// A wildfire's shield breaking: its `mob_attack` hits the living attacker for 8.
    fn shield_retort(&mut self, level: usize, wildfire: i32, target: i32) {
        let Some(member) = self.entities[level].member(target) else {
            return;
        };
        let Some(culprit) = self.entities[level].get(wildfire).and_then(|entity| self.culprit_of(level, entity.uuid)) else {
            return;
        };
        let source = DamageSource {
            kind: calcite_data::damage_type_ids::MOB_ATTACK.get(),
            causing: Some(culprit.clone()),
            direct: Some(culprit),
            position: None,
            projectile_motion: None,
            burning_arrow: None,
        };
        self.hurt_member(level, member, &source, super::mob::friendsandfoes::wildfire::SHIELD_RETORT);
    }

    /// `WildfireSummonBlazeTask.tick`: a blaze at the block's bottom centre, after the wildfire's target, owned by it,
    /// as a mob summons one.
    fn summon_blaze(&mut self, level: usize, wildfire: i32, [x, y, z]: [i32; 3], target: i32) {
        let Some(owner) = self.entities[level].get(wildfire).map(|entity| entity.uuid) else {
            return;
        };
        let Some(kind) = calcite_data::entity_type_id("minecraft:blaze") else {
            return;
        };
        let Some(mut blaze) = create_entity(kind, self.shared.next_entity_id()) else {
            return;
        };
        blaze.body.snap_to([f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5], [0.0, 0.0]);
        if let Behavior::Mob(mob) = &mut blaze.behavior {
            mob.target = Some(target);
            if let super::mob::MobKind::Nether(super::mob::nether::Nether::Blaze(state)) = &mut mob.kind {
                state.wildfire = Some(owner);
            }
        }
        mob::finalize_spawn(&mut blaze, &mut self.shared.world, level, mob::SpawnReason::MobSummoned, &mut mob::NoHost);
        self.spawn_entity(level, blaze);
    }

    /// `createIllusion`: made, then kept only if it could stand at its point of the ring.
    fn spawn_illusion(&mut self, level: usize, at: &illusioner::IllusionAt) {
        let Some(kind) = calcite_data::entity_type_id(illusioner::ILLUSIONER) else {
            return;
        };
        let Some(mut illusion) = create_entity(kind, self.shared.next_entity_id()) else {
            return;
        };
        let ground = illusioner::Ground { world: &self.shared.world, level, store: Some(&self.entities[level]) };
        let Some(effects) = illusioner::make_illusion(&mut illusion, at, &ground) else {
            return;
        };
        let (id, position) = (illusion.id, illusion.body.position);
        self.spawn_entity(level, illusion);
        self.apply_entity_effects(level, id, position, effects);
    }

    /// `SummonIceChunkGoal.summonIceChunk`: `createWithOwnerAndTarget`, then `addFreshEntity`.
    fn summon_ice_chunk(&mut self, level: usize, caster: i32, target: i32) {
        let Some(owner) = self.entities[level].get(caster).map(|entity| entity.uuid) else {
            return;
        };
        let Some((uuid, position, height)) = self.member_spot(level, target) else {
            return;
        };
        let Some(kind) = ice_chunk::kind() else {
            return;
        };
        let Some(mut entity) = create_entity(kind, self.shared.next_entity_id()) else {
            return;
        };
        if let Behavior::Fnf(fnf) = &mut entity.behavior {
            let FnfEntity::IceChunk(chunk) = fnf.as_mut();
            chunk.owner = Some(owner);
            chunk.target = Some(uuid);
        }
        entity.body.position = ice_chunk::summoned_position(position, height);
        self.spawn_entity(level, entity);
    }

    /// A living member's uuid, position and `getBbHeight`.
    fn member_spot(&self, level: usize, id: i32) -> Option<(u128, [f64; 3], f32)> {
        match self.entities[level].member(id)? {
            Member::Player(connection) => {
                let player = self.player(connection)?;
                Some((player.uuid(), player.position(), player.dimensions(&self.shared).height))
            }
            Member::Entity(id) => {
                let entity = self.entities[level].get(id).filter(|entity| mob::state(entity).is_some())?;
                Some((entity.uuid, entity.body.position, entity.size().height))
            }
        }
    }

    /// `setTicksFrozen`, whether or not the entity can freeze.
    pub(in crate::game) fn set_entity_frozen(&mut self, level: usize, id: i32, ticks: i32) {
        if let Some(entity) = self.entities[level].get_mut(id) {
            entity.data.set(TICKS_FROZEN, EntityValue::Int(ticks));
        }
    }

    /// `if (canFreeze()) setTicksFrozen(ticks)`.
    fn freeze_member(&mut self, level: usize, member: Member, ticks: i32) {
        match member {
            Member::Player(connection) => {
                if let Some(player) = self.player_mut(connection) {
                    player.freeze_if_able(ticks);
                }
            }
            Member::Entity(id) => {
                if let Some(entity) = self.entities[level].get_mut(id)
                    && mob::state(entity).is_some()
                    && entity.can_freeze()
                {
                    entity.data.set(TICKS_FROZEN, EntityValue::Int(ticks));
                }
            }
        }
    }

    /// `damageHitEntities`: every living one in reach that lives, is not invulnerable, is not the owner and is not its
    /// ally takes 12 magic damage, from the chunk and its owner if it has one, and freezes.
    fn ice_chunk_hit(&mut self, level: usize, chunk: i32, hit: &ice_chunk::Hit) {
        let members = self.entities[level].members_near(&hit.area);
        let owner = hit.owner.and_then(|uuid| match self.projectile_owner(level, uuid) {
            Owner::Player(connection) => Some((uuid, self.player(connection)?.level_index(), Member::Player(connection))),
            Owner::Living(owner_level, id) => Some((uuid, owner_level, Member::Entity(id))),
            Owner::Other | Owner::Gone => None,
        });
        let owner = owner.filter(|&(_, owner_level, _)| owner_level == level);
        for member in members {
            let Some(uuid) = self.living_member(level, member, &hit.area) else {
                continue;
            };
            let source = match owner {
                None => DamageSource::of(MAGIC.get()),
                Some((owner_uuid, owner_level, caster)) => {
                    if owner_uuid == uuid || self.allied_across((owner_level, caster), (level, member)) {
                        continue;
                    }
                    let direct = self.entities[level].get(chunk).and_then(|entity| self.culprit_of(level, entity.uuid));
                    let (Some(direct), Some(causing)) = (direct, self.culprit_of(owner_level, owner_uuid)) else {
                        continue;
                    };
                    DamageSource { kind: INDIRECT_MAGIC.get(), causing: Some(causing), direct: Some(direct), position: None, projectile_motion: None, burning_arrow: None }
                }
            };
            self.hurt_member(level, member, &source, ice_chunk::HIT_DAMAGE);
            self.freeze_member(level, member, ice_chunk::FROZEN_TICKS);
        }
    }
}
