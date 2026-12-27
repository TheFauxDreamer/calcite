//! What the Aether's `Sentry` and `Swet` have of the `Slime` they extend, though neither ever changes its size.

use super::super::mob_mut;
use super::super::voice::sound_id;
use super::{Aether, aether, sentry, swet};
use crate::game::entities::data::SILENT;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::play::body::{Footstep, Physique, Place};

const VOLUME_PER_SIZE: f32 = 0.4;
const SQUISH_PITCH_DIVISOR: f32 = 0.8;
const SEAT_SINK_PER_SIZE: f64 = 0.015625;

pub fn is_cube(entity: &Entity) -> bool {
    aether(entity).is_some_and(Aether::cube)
}

pub fn volume(size: i32) -> f32 {
    VOLUME_PER_SIZE * size as f32
}

/// `getSize`, as things are now.
pub fn size(entity: &Entity) -> Option<i32> {
    match aether(entity)? {
        Aether::Sentry(_) => Some(sentry::SIZE),
        Aether::Swet(_) => Some(swet::size(!entity.passengers.is_empty())),
        _ => None,
    }
}

/// `AbstractCubeMob.tick` after a mob's own: the squish of one that lands. Whether it is one of these.
pub fn land(entity: &mut Entity, effects: &mut Vec<Effect>) -> bool {
    let Some(size) = size(entity) else {
        return false;
    };
    let on_ground = entity.body.on_ground;
    let mob = mob_mut(&mut entity.behavior);
    let source = mob.sound_source();
    let super::MobKind::Aether(aether) = &mut mob.kind else {
        return false;
    };
    let (landed, sound) = match aether {
        Aether::Sentry(sentry) => (&mut sentry.landed, sentry::SQUISH),
        Aether::Swet(swet) => (&mut swet.landed, swet::SQUISH),
        _ => return false,
    };
    if on_ground && !std::mem::replace(landed, on_ground) {
        let pitch = super::voice_pitch(entity) / SQUISH_PITCH_DIVISOR;
        if !entity.data.boolean(SILENT) {
            let squish = Footstep { sound: sound_id(sound).into(), volume: volume(size), pitch, position: entity.body.position };
            effects.push(Effect::Sound(squish, source));
        }
    } else {
        *landed = on_ground;
    }
    true
}

/// `jumpFromGround`. Whether it is one of these.
pub fn jump_from_ground(entity: &mut Entity, place: &Place, physique: &Physique) -> bool {
    let power = match aether(entity) {
        Some(Aether::Sentry(_)) if !sentry::awake(&entity.data) => return true,
        Some(Aether::Sentry(_)) => entity.body.jump_power(place, physique, 1.0),
        Some(Aether::Swet(_)) => swet::jump_power(entity),
        _ => return false,
    };
    entity.body.delta[1] = f64::from(power);
    entity.body.needs_sync = true;
    true
}

/// `getPassengerRidingPosition`, from where the mob stands. A swet's is by the size it has now, whatever its box is.
pub fn seat(entity: &Entity) -> Option<[f64; 3]> {
    let (size, scale) = (size(entity)?, super::state(entity)?.scale());
    let sink = SEAT_SINK_PER_SIZE * f64::from(size) * f64::from(scale);
    let (height, lift) = match aether(entity) {
        Some(Aether::Swet(_)) => (entity.definition().height * size as f32 * scale * scale, swet::SEAT_LIFT),
        _ => (entity.size().height, 0.0),
    };
    Some([0.0, f64::from(height) - sink + lift, 0.0])
}
