use calcite_nbt::{Compound, Tag};
use calcite_random::RandomSource;

use super::super::spawn::{Circumstances, SpawnReason, finalize_mob};
use super::super::{MobKind, mob_mut};
use super::RaiderClass;
use super::gear::{gear, ominous_banner};
use calcite_items::EquipmentSlot;
use crate::game::entities::entity::Entity;

const LEADER_CHANCE: f32 = 0.06;
const PATROL_DESPAWN_DISTANCE_SQR: f64 = 16384.0;
const PATROL_TARGET_SPREAD_MIN: i32 = -500;
const PATROL_TARGET_SPREAD: i32 = 1000;

#[derive(Default)]
pub struct Patrol {
    pub target: Option<[i32; 3]>,
    pub leader: bool,
    pub patrolling: bool,
}

impl Patrol {
    pub fn set_target(&mut self, target: [i32; 3]) {
        self.target = Some(target);
        self.patrolling = true;
    }

    pub fn remove_when_far_away(&self, distance_sqr: f64) -> bool {
        !self.patrolling || distance_sqr > PATROL_DESPAWN_DISTANCE_SQR
    }

    pub fn save(&self, put: &mut impl FnMut(&str, Tag)) {
        if let Some(target) = self.target {
            put("patrol_target", Tag::IntArray(target.to_vec()));
        }
        put("PatrolLeader", Tag::Byte(i8::from(self.leader)));
        put("Patrolling", Tag::Byte(i8::from(self.patrolling)));
    }

    pub fn load(&mut self, tag: &Compound) {
        self.target = match tag.int_array("patrol_target") {
            Some(&[x, y, z]) => Some([x, y, z]),
            _ => None,
        };
        self.leader = tag.boolean("PatrolLeader").unwrap_or(false);
        self.patrolling = tag.boolean("Patrolling").unwrap_or(false);
    }
}

pub fn lead_patrol(entity: &mut Entity) {
    if let MobKind::Raider(raider) = &mut mob_mut(&mut entity.behavior).kind {
        raider.patrol.leader = true;
    }
    find_patrol_target(entity);
}

/// `PatrollingMonster.findPatrolTarget`: somewhere up to 500 blocks away on each axis.
pub fn find_patrol_target(entity: &mut Entity) {
    let [x, y, z] = entity.body.block_position();
    let dx = PATROL_TARGET_SPREAD_MIN + entity.random.next_int_bounded(PATROL_TARGET_SPREAD);
    let dz = PATROL_TARGET_SPREAD_MIN + entity.random.next_int_bounded(PATROL_TARGET_SPREAD);
    if let MobKind::Raider(raider) = &mut mob_mut(&mut entity.behavior).kind {
        raider.patrol.set_target([x + dx, y, z + dz]);
    }
}

pub fn finalize(entity: &mut Entity, spawn: &Circumstances, random: &mut impl RandomSource) {
    let Some(class) = super::super::state(entity).and_then(super::raider).map(|raider| match raider.class {
        RaiderClass::Witch(_) => Order::Plain,
        RaiderClass::Pillager(_) => Order::GearFirst,
        RaiderClass::Vindicator(_) => Order::GearLast,
        RaiderClass::Evoker(_) | RaiderClass::Ravager(_) | RaiderClass::Iceologer(_) => Order::Plain,
        RaiderClass::Illusioner(_) | RaiderClass::FnfIllusioner(..) => Order::Bow,
    }) else {
        return;
    };
    if class == Order::Bow {
        super::spellcaster::equip_illusioner(mob_mut(&mut entity.behavior));
    }
    if class == Order::GearFirst {
        super::illager::equip(entity, random, &spawn.hazard);
    }
    finalize_patroller(entity, spawn, random);
    finalize_mob(entity, random);
    if class == Order::GearLast {
        mob_mut(&mut entity.behavior).navigation.path.set_can_open_doors(true);
        super::illager::equip(entity, random, &spawn.hazard);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Order {
    Plain,
    GearFirst,
    GearLast,
    Bow,
}

fn finalize_patroller(entity: &mut Entity, spawn: &Circumstances, random: &mut impl RandomSource) {
    let mob = mob_mut(&mut entity.behavior);
    let MobKind::Raider(raider) = &mut mob.kind else {
        return;
    };
    let witch = matches!(raider.class, RaiderClass::Witch(_));
    raider.can_join_raid = !witch || spawn.reason != SpawnReason::Natural;
    let draws = !matches!(spawn.reason, SpawnReason::Patrol | SpawnReason::Event | SpawnReason::Structure);
    if draws && random.next_float() < LEADER_CHANCE && raider.can_be_leader() {
        raider.patrol.leader = true;
    }
    let leader = raider.patrol.leader;
    if spawn.reason == SpawnReason::Patrol {
        raider.patrol.patrolling = true;
    }
    if leader {
        mob.equipment.set(EquipmentSlot::Head, ominous_banner());
        mob.equipment.set_drop_chance(EquipmentSlot::Head, gear().captain_drop_chance);
    }
}
