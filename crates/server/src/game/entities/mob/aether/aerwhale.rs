//! `Aerwhale`: a whale that glides from one far point to the next, turning a little at a time. Nothing steers it but
//! that, except for a player whom a command, or their name, seats on it.

use calcite_ai::{Flag, Flags, Goal, LookStyle, MobView, MoveStyle};
use calcite_data::attribute_ids::FLYING_SPEED;
use calcite_java::mth::{DEG_TO_RAD, RAD_TO_DEG, atan2, cos, sin, wrap_degrees};
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use super::super::interact::{Held, Interacted, Interactor, Swing};
use super::super::view::MobCtx;
use super::super::{MobState, mob_mut};
use super::mount::Rider;
use super::{AIR_SPEED, Aether, AetherEffect};
use crate::game::Game;
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::Entity;
use crate::game::entities::leash;
use crate::game::entities::tick::Effect;
use crate::game::play::body::{Physique, Place};

pub const AERWHALE: &str = "aether:aerwhale";
pub const VOLUME: f32 = 2.0;
pub const MAX_CLUSTER_SIZE: i32 = 1;
const X_ROT_O: u8 = 16;
const X_ROT: u8 = 17;
const Y_ROT: u8 = 18;
const PITCH_STEP: f32 = 0.2;
const YAW_STEP: f32 = 0.5;
const QUARTER_TURN: f32 = 90.0;
const COURSE: f64 = 16.0;
const FAR: f64 = 32.0;
const ARRIVED: f64 = 1.0;
const FEELERS: i32 = 6;
const LEASH_SNAPS: f32 = 10.0;
const LEASH_PULLS: f32 = 6.0;
const LEASH_PULL: f64 = 0.4;
const DRAG: f64 = 0.98;
const THRUST: f64 = 0.05;
const LIFT: f64 = 0.02;
/// Whom the whales let ride them: SerenityLowes.
const QUEEN: u128 = 0x031025bd_0a15_439b_9c55_06a20d0de76f;
const HAIL: &str = "Serenity is the queen of W(h)ales!!";

#[derive(Default)]
pub struct Aerwhale {
    pub rider: Option<Rider>,
}

pub fn constructed(mob: &mut MobState) {
    mob.controls.movement.style = MoveStyle::Blank;
    mob.controls.look.style = LookStyle::Still;
    mob.selectors.goals.add_goal(1, Box::new(SetTravelCourse));
}

fn set_angle(data: &mut SynchedData, slot: u8, angle: f32) {
    data.set(slot, EntityValue::Float(wrap_degrees(angle)));
}

pub fn tick_start(data: &mut SynchedData) {
    let pitch = data.float(X_ROT);
    set_angle(data, X_ROT_O, pitch);
}

/// `aiStep` after a mob's own: it faces the way its data says.
pub fn ai_step_end(entity: &mut Entity) {
    let yaw = entity.data.float(Y_ROT);
    entity.body.rotation = [yaw, entity.data.float(X_ROT)];
    entity.body.head = yaw;
    mob_mut(&mut entity.behavior).living.y_body_rot = yaw;
}

/// `travel`: with anyone but a player on its back it stays where it is.
pub fn travel(entity: &mut Entity, place: &Place, physique: &Physique, input: [f32; 3]) {
    if entity.passengers.is_empty() {
        return super::super::flight::travel_flying(entity, place, physique, input, AIR_SPEED);
    }
    let rider = match super::aether(entity) {
        Some(Aether::Aerwhale(whale)) => whale.rider,
        _ => None,
    };
    let Some((rider, jumping)) = rider.and_then(|rider| Some((rider, rider.jumping?))) else {
        return;
    };
    let yaw = rider.rotation[0] + QUARTER_TURN;
    entity.body.rotation = [yaw, -rider.rotation[1]];
    entity.body.head = rider.rotation[0];
    let [dx, dy, dz] = entity.body.delta;
    let (heading, climb) = (f64::from(yaw).to_radians(), f64::from(-rider.rotation[1]).to_radians());
    entity.body.delta = if jumping {
        [0.0; 3]
    } else {
        [DRAG * (dx + THRUST * heading.cos() * climb.cos()), DRAG * (dy + LIFT * climb.sin()), DRAG * (dz + THRUST * heading.sin() * climb.cos())]
    };
    // What the rider's keys add is their client's to know: a server has none of it.
    super::super::flight::travel_flying(entity, place, physique, [0.0; 3], AIR_SPEED);
}

pub fn interact(player: &Interactor) -> Option<Interacted> {
    (player.uuid == QUEEN).then(|| Interacted {
        swing: Some(Swing::Predicted),
        held: Held::Kept,
        effects: vec![Effect::Ride(player.uuid), Effect::Aether(Box::new(AetherEffect::HailQueen))],
    })
}

/// `SetTravelCourseGoal`.
struct SetTravelCourse;

impl<'a> Goal<MobCtx<'a>> for SetTravelCourse {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move, Flag::Look])
    }

    fn trace_name(&self) -> &'static str {
        "SetTravelCourseGoal"
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        let movement = &mob.controls.movement;
        let (wanted, position) = (movement.wanted(), mob.me.body.position);
        let gap: f64 = [0, 1, 2].map(|axis| wanted[axis] - position[axis]).iter().map(|gap| gap * gap).sum();
        !movement.has_wanted() || gap < ARRIVED
    }

    fn can_continue_to_use(&mut self, _: &mut MobCtx<'a>) -> bool {
        false
    }

    fn start(&mut self, mob: &mut MobCtx<'a>) {
        let mut draw = || f64::from((mob.random.next_float() * 2.0 - 1.0) * COURSE as f32);
        let (x, z, y) = (draw(), draw(), draw());
        let further = |way: f64| if way >= 0.0 { way + FAR } else { way - FAR };
        let position = mob.me.body.position;
        let level = &mob.me.world.levels[mob.me.level];
        let height = (position[1] + y).clamp(f64::from(level.lowest_land()), f64::from(level.max_y() + 1));
        mob.controls.movement.set_wanted_position([further(x) + position[0], height, further(z) + position[2]], 1.0);
    }
}

fn approach(from: f32, to: f32, step: f32) -> f32 {
    let to = from + wrap_degrees(to - from);
    if from < to { (from + step).clamp(from, to) } else { (from - step).clamp(to, from) }
}

/// `AerwhaleMoveControl.tick`.
pub fn steer(mob: &mut MobCtx<'_>) {
    if mob.carrying || calcite_data::entity_types()[mob.kind].name != AERWHALE {
        return;
    }
    let (wanted, position) = (mob.controls.movement.wanted(), mob.me.body.position);
    let way @ [x, y, z] = [0, 1, 2].map(|axis| wanted[axis] - position[axis]);
    if blocked(mob, way) {
        mob.controls.movement.set_wait();
    }
    let body = &mut *mob.me.body;
    let pitch = approach(wrap_degrees(body.rotation[1]), (atan2(y, (x * x + z * z).sqrt()) * f64::from(RAD_TO_DEG)) as f32, PITCH_STEP);
    let yaw = approach(wrap_degrees(body.rotation[0] + QUARTER_TURN), wrap_degrees(atan2(z, x) as f32 * RAD_TO_DEG), YAW_STEP);
    body.rotation = [yaw - QUARTER_TURN, pitch];
    body.head = yaw;
    mob.me.living.y_body_rot = yaw;
    let speed = mob.me.living.attributes.value(FLYING_SPEED);
    let part = |share: f32| speed * f64::from(share);
    mob.me.body.delta = [part(cos(f64::from(yaw * DEG_TO_RAD))), part(sin(f64::from(pitch * DEG_TO_RAD))), part(sin(f64::from(yaw * DEG_TO_RAD)))];
    mob.synched.push((X_ROT, EntityValue::Float(wrap_degrees(pitch))));
    mob.synched.push((Y_ROT, EntityValue::Float(wrap_degrees(yaw - QUARTER_TURN))));
    follow_leash(mob);
}

/// `isColliding`: whether anything is in the way for the next six blocks.
fn blocked(mob: &MobCtx<'_>, way: [f64; 3]) -> bool {
    let length = way.iter().map(|axis| axis * axis).sum::<f64>().sqrt();
    let step = if length < f64::from(1.0e-5_f32) { [0.0; 3] } else { way.map(|axis| axis / length) };
    let mut shift = [0.0; 3];
    (0..FEELERS).any(|_| {
        shift = [0, 1, 2].map(|axis| shift[axis] + step[axis]);
        !mob.no_collision_moved(shift)
    })
}

/// The leash as the mod once copied it from the game: it pulls at six blocks, and comes off at ten.
fn follow_leash(mob: &mut MobCtx<'_>) {
    let Some(holder) = mob.leash.as_ref().and_then(|leash| leash.holder()) else {
        return;
    };
    let at = mob.store.get(holder).map(|holder| holder.body.position).or_else(|| mob.glimpse(holder).map(|player| player.position));
    let Some(at) = at else {
        return;
    };
    let body = &mut *mob.me.body;
    let gap = [0, 1, 2].map(|axis| at[axis] - body.position[axis]);
    let flat = gap.map(|axis| axis as f32);
    let distance = (flat[0] * flat[0] + flat[1] * flat[1] + flat[2] * flat[2]).sqrt();
    if distance > LEASH_SNAPS {
        mob.effects.push(Effect::Aether(Box::new(AetherEffect::SlipLeash)));
    } else if distance > LEASH_PULLS {
        for (axis, gap) in gap.into_iter().enumerate() {
            let share = gap / f64::from(distance);
            body.delta[axis] += (share * share * LEASH_PULL).copysign(share);
        }
        super::check_slow_fall(body);
    }
}

impl Game {
    /// `dropLeash` of a mob whose own turn finds it too far away.
    pub(in crate::game) fn slip_leash(&mut self, level: usize, id: i32) {
        if let Some(unleashed) = self.entities[level].get_mut(id).and_then(|entity| leash::drop_leash(entity, true, true)) {
            self.unleashed(level, id, unleashed);
        }
    }

    pub(in crate::game) fn hail_queen(&self, level: usize) {
        let chat = crate::game::SystemChat::new(&calcite_nbt::Tag::String(HAIL.to_owned()), false);
        for (id, _) in self.in_game().filter(|(_, player)| player.level_index() == level) {
            self.send_system_chat(id, &chat);
        }
    }
}
