//! What the Aether's projectiles do to whom they hit, and what striking them does (`game/entities/projectile/aether.rs`).

use calcite_data::{damage_type_id, tagged};
use calcite_items::EquipmentSlot;
use calcite_protocol::play::{self, SimpleParticles};
use calcite_random::RandomSource;

use super::Game;
use super::entities::projectile::Throwable;
use super::entities::projectile::aether::{recoil, shot_mut, shot_of};
use super::entities::{Behavior, Heard, Member, Strike, create_entity, mob};
use super::play::{DamageSource, EffectInstance, effect_id};
use super::play::body::Footstep;
use super::sounds::HOSTILE;
use crate::messages::ConnectionId;
use crate::modded::aether::player::payload;
use crate::physics::Aabb;

const ENTITY_TYPES: &str = "minecraft:entity_type";
const FIRE_MOBS: &str = "aether:fire_mob";
const SENTRY_BOOTS: &str = "aether:sentry_boots";
const LIGHTNING_BOLT: &str = "minecraft:lightning_bolt";
const WEAKNESS: &str = "minecraft:weakness";
const CRIT: &str = "minecraft:crit";
const CLOUD_DAMAGE: f32 = 5.0;
const FIRE_MOB_BONUS: f32 = 3.0;
const FIRE_DAMAGE: f32 = 15.0;
const FIRE_TICKS: i32 = 120;
const ICE_DAMAGE: f32 = 7.0;
const THUNDER_DAMAGE: f32 = 5.0;
const THUNDER_KNOCKBACK: f64 = 0.25;
const WEAKNESS_TICKS: i32 = 10;
const BREAK_VOLUME: f32 = 2.0;
const BREAK_SPREAD: f32 = 0.2;
const BREAK_PITCH: f32 = 1.2;
const BURST_PARTICLES: usize = 20;
const BURST_SPREAD: f64 = 0.5;
const HAMMER_DAMAGE: f32 = 7.0;
const HAMMER_LIFT: f64 = 0.6;
const HAMMER_REACH: f64 = 5.0;
const HAMMER_EVENT: u8 = 70;
const SHIELD_WEAR: f32 = 3.0;
const SNOWBALL_LIFT: f64 = 0.5;
const SNOWBALL_SHOVE: f64 = 1.5;
const HIT_AIR_TICKS: f32 = 10.0;
const FIRE_REBOUND: [f64; 3] = [0.25, 0.15, 0.25];
const ICE_REBOUND: f64 = 2.5;
const THUNDER_REBOUND: f64 = 0.15;
const REBOUND_PER_DAMAGE: f32 = 8.0;
const SPARKS: i32 = 15;
const SPARK_SPREAD: f32 = 0.2;

pub struct ShotHit {
    pub target: Member,
    pub kind: usize,
    pub shot: Throwable,
    pub owner: Option<u128>,
    pub position: [f64; 3],
    pub delta: [f64; 3],
}

impl Game {
    pub(super) fn shot_hits(&mut self, level: usize, id: i32, hit: &ShotHit) {
        if !self.is_living(level, hit.target) {
            return;
        }
        let owned = match hit.target {
            Member::Player(connection) => self.player(connection).is_some_and(|player| Some(player.uuid()) == hit.owner),
            Member::Entity(target) => self.entities[level].get(target).is_some_and(|entity| Some(entity.uuid) == hit.owner),
        };
        match hit.shot {
            Throwable::CloudCrystal => {
                let bonus = if tagged(ENTITY_TYPES, FIRE_MOBS, hit.kind as u32) { FIRE_MOB_BONUS } else { 0.0 };
                self.crystal_weakens(level, id, hit, ("aether:cloud_crystal", CLOUD_DAMAGE + bonus));
            }
            Throwable::IceCrystal if !owned => self.crystal_weakens(level, id, hit, ("aether:ice_crystal", ICE_DAMAGE)),
            Throwable::FireCrystal => {
                if self.shot_hurts(level, id, hit, ("aether:fire_crystal", FIRE_DAMAGE)).1 {
                    self.ignite_member(level, hit.target, FIRE_TICKS);
                    self.crystal_breaks(level, id, hit.position);
                }
            }
            Throwable::ThunderCrystal if !owned => {
                let (source, _) = self.shot_hurts(level, id, hit, ("aether:thunder_crystal", THUNDER_DAMAGE));
                if let Some(source) = source {
                    self.thunder_knocks(level, hit, &source);
                }
            }
            Throwable::ZephyrSnowball => self.snowball_blows(level, hit),
            _ => {}
        }
    }

    fn shot_hurts(&mut self, level: usize, id: i32, hit: &ShotHit, (damage_type, amount): (&str, f32)) -> (Option<DamageSource>, bool) {
        let Some(damage_type) = damage_type_id(damage_type) else {
            return (None, false);
        };
        let [x, _, z] = hit.delta;
        let strike = Strike { target: hit.target, damage_type, amount, owner: hit.owner, motion: [x, z], burn_ticks: None, weapon: None, from: None };
        let Some(source) = self.strike_source(level, id, &strike) else {
            return (None, false);
        };
        let hurt = self.hurt_member(level, hit.target, &source, amount);
        (Some(source), hurt)
    }

    /// `WeaknessDamage`.
    fn crystal_weakens(&mut self, level: usize, id: i32, hit: &ShotHit, damage: (&str, f32)) {
        if self.shot_hurts(level, id, hit, damage).1 {
            let weakness = EffectInstance::new(effect_id(WEAKNESS).expect("vanilla has weakness"), WEAKNESS_TICKS, 0, false, true);
            self.add_member_effect(level, hit.target, weakness, None);
            self.crystal_breaks(level, id, hit.position);
        }
    }

    /// Breaks a crystal where it was when it hit, before that tick's move.
    fn crystal_breaks(&mut self, level: usize, id: i32, position: [f64; 3]) {
        self.shot_shatters(level, id, position);
        if let Some(entity) = self.entities[level].get_mut(id) {
            entity.body.position = position;
        }
        self.discard_entity(level, id);
    }

    /// The sound of a crystal that broke on something.
    pub(super) fn shot_shatters(&mut self, level: usize, id: i32, position: [f64; 3]) {
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        let Some(sound) = shot_of(entity).and_then(|(shot, _)| shot.break_sound()) else {
            return;
        };
        let pitch = entity.random.next_float() - entity.random.next_float() * BREAK_SPREAD + BREAK_PITCH;
        let sound = Footstep { sound: mob::sound_id(sound).into(), volume: BREAK_VOLUME, pitch, position };
        self.play_heard(level, id, &Heard { sound, source: HOSTILE, entity: false, except: None });
    }

    fn thunder_knocks(&mut self, level: usize, hit: &ShotHit, source: &DamageSource) {
        match hit.target {
            Member::Player(connection) => {
                self.player_suffers(connection, |player, _| {
                    let at = player.position();
                    player.shove_by(THUNDER_KNOCKBACK, (hit.position[0] - at[0], hit.position[2] - at[2]));
                });
            }
            Member::Entity(target) => {
                self.affect_mob(level, target, |entity, _, effects| {
                    let at = entity.body.position;
                    let away = (THUNDER_KNOCKBACK, hit.position[0] - at[0], hit.position[2] - at[2]);
                    mob::knock_back(entity, source, away, (THUNDER_DAMAGE, false), effects);
                });
            }
        }
    }

    /// `ZephyrSnowball.onHitEntity`: a shield takes it, and nobody is blown away in sentry boots.
    fn snowball_blows(&mut self, level: usize, hit: &ShotHit) {
        let boots = calcite_data::entry_id("minecraft:item", SENTRY_BOOTS);
        let [dx, _, dz] = hit.delta;
        match hit.target {
            Member::Player(connection) => {
                let blown = self.player_suffers(connection, |player, arena| {
                    if player.equipped(EquipmentSlot::Feet).is_some_and(|stack| Some(stack.item) == boots) {
                        return None;
                    }
                    if player.wear_shield(SHIELD_WEAR, arena) {
                        return None;
                    }
                    let [x, y, z] = player.motion();
                    player.set_motion([x + dx * SNOWBALL_SHOVE, y + SNOWBALL_LIFT, z + dz * SNOWBALL_SHOVE]);
                    Some(player.entity_id())
                });
                if let Some(Some(player)) = blown {
                    let body = [&player.to_be_bytes()[..], &dx.to_be_bytes(), &dz.to_be_bytes()].concat();
                    self.send_aether(connection, payload("aether:zephyr_snowball_knockback_player", &body));
                }
            }
            Member::Entity(target) => {
                if let Some(entity) = self.entities[level].get_mut(target) {
                    let shod = matches!(&entity.behavior, Behavior::Mob(mob) if mob.equipment.get(EquipmentSlot::Feet).is_some_and(|stack| Some(stack.item) == boots));
                    if !shod {
                        let [x, y, z] = entity.body.delta;
                        entity.body.delta = [x + dx * SNOWBALL_SHOVE, y + SNOWBALL_LIFT, z + dz * SNOWBALL_SHOVE];
                    }
                }
            }
        }
    }

    /// `HammerProjectile.onHitEntity` and `onHitBlock`: one target, or all around.
    pub(super) fn hammer_lands(&mut self, level: usize, id: i32, target: Option<Member>) {
        let targets = match target {
            Some(target) => vec![target],
            None => {
                let Some(area) = self.entities[level].get(id).map(|entity| entity.bounding_box().inflate([HAMMER_REACH; 3])) else {
                    return;
                };
                self.members_within(level, &area).into_iter().filter(|member| *member != Member::Entity(id)).collect()
            }
        };
        for target in targets {
            self.hammer_launches(level, id, target);
        }
        self.send_to_entity_trackers(level, id, &play::entity_event(id, HAMMER_EVENT));
    }

    pub(in crate::game) fn members_within(&self, level: usize, area: &Aabb) -> Vec<Member> {
        let store = &self.entities[level];
        let within = |member: &Member| match member {
            Member::Player(connection) => self.player(*connection).is_some_and(|player| !player.is_spectator() && player.bounding_box(&self.shared).intersects(area)),
            Member::Entity(id) => store.get(*id).is_some_and(|entity| !entity.removed && entity.bounding_box().intersects(area)),
        };
        store.members_near(area).into_iter().filter(within).collect()
    }

    /// `HammerProjectile.launchTarget`: whom it hits flies, unless they threw it or carry who did.
    fn hammer_launches(&mut self, level: usize, id: i32, target: Member) {
        let Some((position, delta, owner)) = self.entities[level].get(id).and_then(|entity| match &entity.behavior {
            Behavior::Projectile(projectile) if projectile.throwable == Throwable::HammerProjectile => Some((entity.body.position, entity.body.delta, projectile.owner)),
            _ => None,
        }) else {
            return;
        };
        let target_id = match target {
            Member::Player(connection) => self.player(connection).map(|player| player.entity_id()),
            Member::Entity(id) => Some(id),
        };
        let Some(target_id) = target_id.filter(|_| self.is_living(level, target)) else {
            return;
        };
        let thrower = owner.and_then(|owner| self.id_and_vehicle(level, owner));
        if thrower.is_some_and(|(thrower, vehicle)| thrower == target_id || vehicle == Some(target_id)) {
            return;
        }
        let hit = ShotHit { target, kind: 0, shot: Throwable::HammerProjectile, owner, position, delta };
        self.shot_hurts(level, id, &hit, ("minecraft:thrown", HAMMER_DAMAGE));
        self.push_member(level, target_id, [delta[0], HAMMER_LIFT, delta[2]]);
    }

    fn id_and_vehicle(&self, level: usize, uuid: u128) -> Option<(i32, Option<i32>)> {
        if let Some(player) = self.player_by_uuid(uuid).and_then(|connection| self.player(connection)).filter(|player| player.level_index() == level) {
            return Some((player.entity_id(), player.vehicle()));
        }
        let store = &self.entities[level];
        store.entity_with_uuid(uuid).and_then(|id| store.get(id)).map(|entity| (entity.id, entity.vehicle))
    }

    /// `HammerProjectileLaunchPacket`: the thrower's client saw the hammer hit someone.
    pub(super) fn client_hammer_hit(&mut self, player: ConnectionId, data: &[u8]) {
        let mut reader = calcite_protocol::Reader::new(data);
        let (Ok(target), Ok(hammer)) = (reader.i32(), reader.i32()) else {
            return;
        };
        let Some(level) = self.player(player).map(|player| player.level_index()) else {
            return;
        };
        if let Some(target) = self.entities[level].member(target) {
            self.hammer_launches(level, hammer, target);
        }
    }

    /// `EntityUtil.summonLightningFromProjectile`: lightning that spares whoever called it.
    pub(super) fn call_lightning(&mut self, level: usize, at: [f64; 3], owner: Option<u128>) {
        let Some(mut bolt) = calcite_data::entity_type_id(LIGHTNING_BOLT).and_then(|kind| create_entity(kind, self.shared.next_entity_id())) else {
            return;
        };
        bolt.body.set_position(at);
        let caller = owner.and_then(|owner| self.id_and_vehicle(level, owner)).map(|(id, _)| id);
        if let Behavior::Lightning(lightning) = &mut bolt.behavior {
            lightning.caller = caller;
        }
        self.spawn_entity(level, bolt);
    }

    /// Whom lightning spares: who called it, what they ride and who rides them (`lightningTracking`).
    pub(super) fn spared_by_lightning(&self, level: usize, bolt: i32) -> Vec<i32> {
        let store = &self.entities[level];
        let caller = store.get(bolt).and_then(|bolt| match &bolt.behavior {
            Behavior::Lightning(lightning) => lightning.caller,
            _ => None,
        });
        let Some(caller) = caller else {
            return Vec::new();
        };
        let (vehicle, riders) = match store.player_connection(caller) {
            Some(connection) => (self.player(connection).and_then(|player| player.vehicle()), Vec::new()),
            None => store.get(caller).map(|entity| (entity.vehicle, entity.passengers.clone())).unwrap_or_default(),
        };
        [caller].into_iter().chain(vehicle).chain(riders).collect()
    }

    /// `thunderCrystalHitItems`: whether a Valkyrie Queen called it, whose lightning spares what lies about.
    pub(super) fn queen_called(&self, level: usize, bolt: i32) -> bool {
        let store = &self.entities[level];
        let Some(Behavior::Lightning(lightning)) = store.get(bolt).map(|bolt| &bolt.behavior) else {
            return false;
        };
        lightning.caller.and_then(|caller| store.get(caller)).is_some_and(mob::aether::queen::is_queen)
    }

    /// `hurtServer` of the crystals that players strike away.
    pub(super) fn hurt_crystal(&mut self, level: usize, id: i32, source: &DamageSource, amount: f32) -> Option<bool> {
        let entity = self.entities[level].get_mut(id)?;
        let (shot, _) = shot_of(entity).filter(|(shot, _)| shot.struck_by_hand())?;
        if shot == Throwable::ThunderCrystal {
            if let Some(from) = source.source_position() {
                recoil(entity, THUNDER_REBOUND + f64::from(amount / REBOUND_PER_DAMAGE), from);
                let position = entity.body.position;
                let sparks = SimpleParticles { particle: calcite_data::particle_id(CRIT), position, spread: [SPARK_SPREAD; 3], speed: [0.0; 3], count: SPARKS };
                self.send_nearby_particles(level, position, &sparks);
            }
            if let Some((_, own)) = self.entities[level].get_mut(id).and_then(shot_mut) {
                own.ticks_in_air += (amount * HIT_AIR_TICKS) as i32;
            }
            return Some(true);
        }
        if entity.invulnerable_to_base(source) {
            return Some(false);
        }
        entity.sync_velocity = true;
        let Some(striker) = &source.causing else {
            return Some(false);
        };
        let look = striker.aim.as_ref().map_or([0.0; 3], |aim| aim.look);
        if shot == Throwable::FireCrystal {
            entity.body.delta = look;
            if let Some((_, own)) = shot_mut(entity) {
                own.power = std::array::from_fn(|axis| look[axis] * FIRE_REBOUND[axis]);
                own.ticks_in_air += (amount * HIT_AIR_TICKS) as i32;
            }
            return Some(true);
        }
        let power = [look[0] * ICE_REBOUND, 0.0, look[2] * ICE_REBOUND];
        entity.body.delta = power;
        if let Some((_, own)) = shot_mut(entity) {
            own.power = power;
            own.attacked = true;
        }
        if let Behavior::Projectile(projectile) = &mut entity.behavior {
            projectile.owner = Some(striker.uuid);
            projectile.owner_id = Some(striker.entity_id);
        }
        Some(true)
    }

    /// `AbstractCrystal.remove`: however a crystal goes, it bursts.
    pub(super) fn crystal_bursts(&mut self, level: usize, id: i32) {
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        let Some(particle) = shot_of(entity).and_then(|(shot, _)| shot.break_particle()) else {
            return;
        };
        let position = entity.body.position;
        let mut spread = || ((f64::from(entity.random.next_float() - 0.5)) * BURST_SPREAD) as f32;
        let bursts: Vec<[f32; 3]> = (0..BURST_PARTICLES).map(|_| [spread(), spread(), spread()]).collect();
        let particle = calcite_data::particle_id(particle);
        for spread in bursts {
            self.send_nearby_particles(level, position, &SimpleParticles { particle, position, spread, speed: [0.0; 3], count: 1 });
        }
    }
}
