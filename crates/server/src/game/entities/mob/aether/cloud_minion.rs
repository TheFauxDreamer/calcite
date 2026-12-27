//! `CloudMinion`: one of the two clouds a Cloud Staff calls to a player's sides, which shoot when the player strikes.

use calcite_java::mth::RAD_TO_DEG;
use calcite_protocol::play::{self, EntityValue};
use calcite_random::RandomSource;

use super::super::voice::sound_id;
use super::{Aether, AetherEffect};
use crate::game::entities::data::{SILENT, SynchedData};
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::play::body::Footstep;
use crate::game::sounds::NEUTRAL;

pub const CLOUD_MINION: &str = "aether:cloud_minion";
const SHOOT: &str = "aether:entity.cloud_minion.shoot";
const OWNER: u8 = 16;
const IS_RIGHT: u8 = 17;
const LIFESPAN: u8 = 18;
const LIFE: i32 = 3600;
const VANISH: u8 = 70;
const FAR: f32 = 2.0;
const QUARTER_TURN: f64 = 90.0;
const BESIDE: f64 = 1.05;
const ABOVE: f64 = 1.0;
const AT_SHOULDER: f64 = 0.4;
const SLOWS: f64 = 0.65;
const AIM_OUT: f32 = 2.0;
const VOLUME: f32 = 0.75;
const PITCH_SPREAD: f32 = 0.2;
const CLOSE: f64 = 1.5;
const APPROACH: f64 = 3.25;

/// The player a minion follows, as they were when its turn began.
#[derive(Clone, Copy)]
pub struct Owner {
    pub uuid: u128,
    pub id: i32,
    pub position: [f64; 3],
    pub rotation: [f32; 2],
    pub head: f32,
    pub alive: bool,
}

#[derive(Default)]
pub struct CloudMinion {
    pub owner: Option<Owner>,
    pub should_shoot: bool,
}

/// What a minion shoots, from where it is.
pub struct MinionShot {
    pub owner: Owner,
    pub position: [f64; 3],
    pub rotation: [f32; 2],
    pub movement: [f64; 3],
    pub on_ground: bool,
}

pub fn owner_id(data: &SynchedData) -> i32 {
    data.int(OWNER)
}

pub fn dismiss(data: &mut SynchedData) {
    data.set(LIFESPAN, EntityValue::Int(0));
}

/// The constructor with an owner: at their side, or over their head if that is far from where the world begins.
pub fn call(entity: &mut Entity, owner: Owner, right: bool) {
    entity.data.set(OWNER, EntityValue::Int(owner.id));
    entity.data.set(IS_RIGHT, EntityValue::Bool(right));
    entity.data.set(LIFESPAN, EntityValue::Int(LIFE));
    entity.no_physics = true;
    entity.body.position = [0.0; 3];
    let place = place_by(entity, &owner);
    entity.body.set_position(place);
    entity.body.rotation = owner.rotation;
}

/// `setPositionFromOwner`: where the minion means to be.
fn place_by(entity: &Entity, owner: &Owner) -> [f64; 3] {
    let [x, y, z] = owner.position;
    let gap = [0, 1, 2].map(|axis| (entity.body.position[axis] - owner.position[axis]) as f32);
    if (gap[0] * gap[0] + gap[1] * gap[1] + gap[2] * gap[2]).sqrt() > FAR {
        return [x, y + ABOVE, z];
    }
    let side = if entity.data.boolean(IS_RIGHT) { -QUARTER_TURN } else { QUARTER_TURN };
    let yaw = (f64::from(owner.rotation[0]) + side) / f64::from(-RAD_TO_DEG);
    [x + calcite_math::sin(yaw) * BESIDE, y + ABOVE, z + calcite_math::cos(yaw) * BESIDE]
}

pub fn tick_end(entity: &mut Entity, effects: &mut Vec<Effect>) {
    let life = entity.data.int(LIFESPAN) - 1;
    entity.data.set(LIFESPAN, EntityValue::Int(life));
    let Some(Aether::CloudMinion(minion)) = super::aether(entity) else {
        return;
    };
    let (owner, shoots) = (minion.owner, minion.should_shoot);
    if life <= 0 || owner.is_some_and(|owner| !owner.alive) {
        effects.push(Effect::ToTrackers(play::entity_event(entity.id, VANISH)));
    }
    let Some(owner) = owner.filter(|owner| life > 0 && owner.alive) else {
        entity.removed = true;
        effects.push(Effect::Discard);
        return;
    };
    let target = place_by(entity, &owner);
    let side = if entity.data.boolean(IS_RIGHT) { 1.0 } else { -1.0 };
    entity.body.rotation = [owner.rotation[0] + side, owner.rotation[1]];
    entity.body.head = owner.head;
    let gap = [0, 1, 2].map(|axis| target[axis] - entity.body.position[axis]);
    let distance = (gap[0] * gap[0] + gap[1] * gap[1] + gap[2] * gap[2]).sqrt();
    if distance >= AT_SHOULDER {
        let near = distance.min(CLOSE);
        entity.body.delta = [0, 1, 2].map(|axis| (entity.body.delta[axis] + gap[axis] / (near * APPROACH)) * near / 2.0);
        return;
    }
    entity.body.delta = entity.body.delta.map(|axis| axis * SLOWS);
    if !shoots {
        return;
    }
    let yaw = calcite_java::mth::wrap_degrees(entity.body.rotation[0] + side * AIM_OUT);
    let shot = MinionShot {
        owner,
        position: entity.body.position,
        rotation: [yaw, entity.body.rotation[1]],
        movement: entity.body.delta,
        on_ground: entity.body.on_ground,
    };
    effects.push(Effect::Aether(Box::new(AetherEffect::MinionShoots(Box::new(shot)))));
    let pitch = (entity.random.next_float() - entity.random.next_float()) * PITCH_SPREAD + 1.0;
    if !entity.data.boolean(SILENT) {
        effects.push(Effect::Sound(Footstep { sound: sound_id(SHOOT).into(), volume: VOLUME, pitch, position: entity.body.position }, NEUTRAL));
    }
    if let Some(Aether::CloudMinion(minion)) = super::aether_mut(entity) {
        minion.should_shoot = false;
    }
}
