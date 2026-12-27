//! `Swet`: jelly that swallows a player, leaps with them and lets them fall; or carries one it takes for its own kind.

use calcite_ai::{CombatView, Combatant, Controlled, Flag, Flags, Goal, MobView, MoveStyle, NearestAttackableTargetGoal, Operation, PlayerGlimpse, Prey, look_at_target, rotlerp};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::{self, EntityValue};
use calcite_random::RandomSource;
use calcite_world::HeightmapKind;

use super::super::interact::{Interacted, Interactor};
use super::super::living::no_ai;
use super::super::view::MobCtx;
use super::super::{MobState, alive, mob_mut};
use super::mount::{self, Mount, Rider};
use super::{Aether, AetherEffect, MobKind, aether, own_sound};
use crate::game::Game;
use crate::game::entities::Entities;
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::mounting::Mount as Mounting;
use crate::game::play::body::{Physique, Place};
use crate::game::sounds::HOSTILE;
use crate::physics::Aabb;

pub const BLUE_SWET: &str = "aether:blue_swet";
pub const GOLDEN_SWET: &str = "aether:golden_swet";
/// Who the swets hunt, as `Prey::Mod`.
pub const SWET_PREY: &str = "aether:swet_prey";
pub const SQUISH: &str = "aether:entity.swet.squish";
pub const SEAT_LIFT: f64 = 0.725;
pub const STEERING_SHARE: f32 = 0.21;
/// The slots of a mount's jumping, which a swet has elsewhere than the animals.
pub const JUMP_SLOTS: [u8; 2] = [19, 20];
const JUMP: &str = "aether:entity.swet.jump";
const ATTACK: &str = "aether:entity.swet.attack";
const MID_JUMP: u8 = 21;
const WATER_DAMAGE: u8 = 22;
const WATER_KEY: &str = "WaterDamageScale";
const DISSOLVE_STEP: f32 = 0.02;
const DISSOLVED: f32 = 0.9;
const DISSOLVE_EVENT: u8 = 70;
const POOF_EVENT: u8 = 60;
const GROUND_EVENT: u8 = 71;
const ASCENT: i32 = 10;
const SLOW_RISE: f64 = 0.05;
const RISE: f64 = 0.07;
const DRIFT: f64 = 1.2;
const HOP: f64 = 0.42_f32 as f64;
const RIDDEN_JUMP: f32 = 0.5;
const LOOSE_JUMP: f32 = 0.325;
const PITCH_SPREAD: f32 = 0.2;
const JUMP_PITCH: f32 = 0.8;
const ATTACK_VOLUME: f32 = 0.5;
const TURN_BACK: f64 = 1.0 / 3.0;
const MAX_TURN: f32 = 90.0;
const JUMP_DELAY_SPREAD: i32 = 20;
const MIN_JUMP_DELAY: i32 = 10;
const HUNTING_HASTE: i32 = 6;
const FULL_TURN: i32 = 360;
const LOOK_AHEAD: f64 = 2.0;
const DROP: i32 = 3;
const MIN_TURN_TIME: i32 = 40;
const TURN_TIME_SPREAD: i32 = 60;
const RADIANS: f32 = std::f32::consts::PI / 180.0;
/// How high it leaps each time it has someone in it, and how far.
const LEAPS: [f64; 3] = [0.65, 0.75, 1.55];
const REACHES: [f32; 3] = [0.1, 0.15, 0.3];

pub struct Swet {
    pub mount: Mount,
    pub landed: bool,
    /// The size its box was last measured with.
    size: i32,
    /// How much of it water has taken, as its data says.
    water: f32,
    dissolved: bool,
    ascend_timer: i32,
    was_on_ground: bool,
    steering: Steering,
}

/// `SwetMoveControl`.
#[derive(Default)]
struct Steering {
    y_rot: f32,
    jump_delay: i32,
    aggressive: bool,
    can_jump: bool,
}

impl Default for Swet {
    fn default() -> Swet {
        Swet { mount: Mount::default(), landed: false, size: size(false), water: 0.0, dissolved: false, ascend_timer: 0, was_on_ground: false, steering: Steering::default() }
    }
}

/// `getSize`: larger with a rider, so that no frog eats it.
pub fn size(ridden: bool) -> i32 {
    if ridden { 2 } else { 1 }
}

pub fn constructed(mob: &mut MobState) {
    mob.controls.movement.style = MoveStyle::Blank;
    let goals = &mut mob.selectors.goals;
    goals.add_goal(0, Box::new(Consume::default()));
    goals.add_goal(1, Box::new(Hunt));
    goals.add_goal(2, Box::new(RandomDirection::default()));
    goals.add_goal(4, Box::new(KeepOnJumping));
    mob.selectors.targets.add_goal(1, Box::new(NearestAttackableTargetGoal::new(Prey::Mod(SWET_PREY), true)));
}

impl Swet {
    /// The move control's first direction, which takes the mob's for radians.
    pub fn face(&mut self, y_rot: f32) {
        self.steering.y_rot = calcite_java::mth::rad_to_deg_float_pi(y_rot);
    }

    /// `sanitizeScale`.
    pub fn shrunk(&self, scale: f32) -> f32 {
        scale - scale * self.water
    }

    pub fn measured_size(&self) -> i32 {
        self.size
    }

    pub fn ridden(&self) -> bool {
        self.mount.rider.is_some()
    }

    fn friend(&self) -> Option<Rider> {
        self.mount.rider.filter(|rider| rider.friendly)
    }

    fn prey(&self) -> bool {
        self.mount.rider.is_some_and(|rider| !rider.friendly)
    }

    fn set_water(&mut self, scale: f32, ridden: bool, data: &mut SynchedData) {
        data.set(WATER_DAMAGE, EntityValue::Float(scale));
        self.water = scale;
        self.size = size(ridden);
    }
}

pub fn is_swet(entity: &Entity) -> bool {
    matches!(aether(entity), Some(Aether::Swet(_)))
}

/// Whether someone steers it.
pub fn friendly(entity: &Entity) -> bool {
    mount::controlling(entity).is_some()
}

pub fn jump_power(entity: &Entity) -> f32 {
    if friendly(entity) { RIDDEN_JUMP } else { LOOSE_JUMP }
}

/// `tick` before a mount's: water dissolves it.
pub fn tick_start(entity: &mut Entity, effects: &mut Vec<Effect>) {
    let (id, wet, ridden) = (entity.id, entity.in_water(), !entity.passengers.is_empty());
    let MobKind::Aether(Aether::Swet(swet)) = &mut mob_mut(&mut entity.behavior).kind else {
        return;
    };
    if wet {
        effects.push(Effect::ToTrackers(play::entity_event(id, DISSOLVE_EVENT)));
        if swet.water < DISSOLVED {
            swet.set_water(swet.water + DISSOLVE_STEP, ridden, &mut entity.data);
        }
    }
    if swet.water >= DISSOLVED {
        effects.push(Effect::ToTrackers(play::entity_event(id, POOF_EVENT)));
        swet.dissolved = true;
    }
}

/// `tick` after a cube's.
pub fn tick_end(entity: &mut Entity, effects: &mut Vec<Effect>) {
    let (friendly, on_ground, thinks) = (friendly(entity), entity.body.on_ground, !no_ai(&entity.data));
    let MobKind::Aether(Aether::Swet(swet)) = &mut mob_mut(&mut entity.behavior).kind else {
        return;
    };
    let delta = &mut entity.body.delta;
    if !on_ground && delta[1] < SLOW_RISE && swet.ascend_timer > 0 {
        *delta = [delta[0] * DRIFT, RISE, delta[2] * DRIFT];
        swet.ascend_timer -= 1;
    }
    if on_ground {
        swet.ascend_timer = ASCENT;
    }
    if thinks {
        swet.was_on_ground = on_ground;
        entity.data.set(MID_JUMP, EntityValue::Bool(!on_ground));
    }
    if friendly {
        entity.body.reset_fall();
    }
    if swet.dissolved {
        effects.push(Effect::Die);
    }
}

fn pacifies(players: &[PlayerGlimpse], id: i32) -> bool {
    players.iter().any(|player| player.glimpse.id == id && player.pacifies_swets)
}

/// `getRootVehicle() instanceof Swet`.
fn swallowed(store: &Entities, players: &[PlayerGlimpse], id: i32) -> bool {
    let vehicle = match players.iter().find(|player| player.glimpse.id == id) {
        Some(player) => player.vehicle,
        None => Some(id),
    };
    vehicle.is_some_and(|vehicle| store.get(store.root_vehicle(vehicle)).is_some_and(is_swet))
}

/// `aiStep` after a mob's own: it lets go of a target that it or another has swallowed, or that it takes for a friend.
pub fn ai_step_end(entity: &mut Entity, (store, players): (&Entities, &[PlayerGlimpse])) {
    let Some(target) = mob_mut(&mut entity.behavior).target else {
        return;
    };
    if !entity.passengers.is_empty() || pacifies(players, target) || swallowed(store, players, target) {
        mob_mut(&mut entity.behavior).target = None;
    }
}

/// The candidates for `Prey::Mod(SWET_PREY)`.
pub fn prey(store: &Entities, players: &[PlayerGlimpse]) -> Vec<Combatant> {
    players.iter().filter(|player| !player.pacifies_swets && !swallowed(store, players, player.glimpse.id)).map(Combatant::of_player).collect()
}

/// `travel`: with a mob in charge it hops along.
pub fn travel(entity: &mut Entity, place: &Place, physique: &Physique, input: [f32; 3]) {
    let speed = mob_mut(&mut entity.behavior).living.speed;
    super::super::swimming::travel(entity, place, physique, input, speed);
    if !alive(entity) || !friendly(entity) {
        return;
    }
    let jumped = entity.data.boolean(JUMP_SLOTS[0]);
    let body = &mut entity.body;
    if body.on_ground && !jumped && (body.delta[0] != 0.0 || body.delta[2] != 0.0) {
        body.delta[1] = HOP;
    }
    body.reset_fall();
}

/// `mobInteract`: a player it takes for a friend gets on, though the hand has done nothing.
pub fn interact(entity: &Entity, player: &Interactor) -> Interacted {
    let mut done = Interacted::pass();
    let whole = matches!(aether(entity), Some(Aether::Swet(swet)) if swet.water <= 0.0);
    if whole && entity.passengers.is_empty() {
        done.effects.push(Effect::Aether(Box::new(AetherEffect::SwetOffered(player.uuid))));
    }
    done
}

pub fn save(swet: &Swet, put: &mut impl FnMut(&str, Tag)) {
    put("Size", Tag::Int(size(swet.ridden()) - 1));
    put("wasOnGround", Tag::Byte(i8::from(swet.landed)));
    put(WATER_KEY, Tag::Float(swet.water));
}

pub fn load(swet: &mut Swet, tag: &Compound, data: &mut SynchedData) {
    swet.landed = tag.boolean("wasOnGround").unwrap_or(false);
    if tag.get(WATER_KEY).is_some() {
        swet.set_water(tag.float(WATER_KEY).unwrap_or(0.0), false, data);
    }
}

fn swet<'m>(mob: &'m mut MobCtx<'_>) -> Option<&'m mut Swet> {
    match mob.aether.as_deref_mut() {
        Some(Aether::Swet(swet)) => Some(swet),
        _ => None,
    }
}

fn play_jump_sound(mob: &mut MobCtx<'_>) {
    let pitch = ((mob.random.next_float() - mob.random.next_float()) * PITCH_SPREAD + 1.0) * JUMP_PITCH;
    own_sound(mob, JUMP, 1.0, pitch);
}

fn set_direction(mob: &mut MobCtx<'_>, y_rot: f32, aggressive: bool) {
    if let Some(swet) = swet(mob) {
        swet.steering.y_rot = y_rot;
        swet.steering.aggressive = aggressive;
    }
}

/// `ConsumeGoal`: with someone in it, it leaps three times and then bursts.
#[derive(Default)]
struct Consume {
    jumps: usize,
    degrees: f32,
}

impl<'a> Goal<MobCtx<'a>> for Consume {
    fn trace_name(&self) -> &'static str {
        "ConsumeGoal"
    }

    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move])
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        swet(mob).is_some_and(|swet| swet.prey())
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>) {
        if self.jumps > LEAPS.len() {
            return;
        }
        if mob.me.body.on_ground {
            mob.effects.push(Effect::ToTrackers(play::entity_event(mob.id, GROUND_EVENT)));
            play_jump_sound(mob);
            self.degrees = mob.random.next_int_bounded(FULL_TURN) as f32;
            match LEAPS.get(self.jumps) {
                Some(leap) => mob.me.body.delta[1] += leap,
                None => mob.effects.push(Effect::Aether(Box::new(AetherEffect::SwetBursts))),
            }
            if !mob.data.boolean(MID_JUMP) {
                self.jumps += 1;
            }
        }
        let degrees = self.degrees;
        let aloft = swet(mob).is_some_and(|swet| !swet.was_on_ground);
        if let Some(reach) = self.jumps.checked_sub(1).and_then(|jump| REACHES.get(jump)).filter(|_| aloft) {
            let radians = f64::from(degrees * RADIANS);
            let delta = &mut mob.me.body.delta;
            delta[0] = f64::from(-(reach * calcite_java::mth::sin(radians)));
            delta[2] = f64::from(reach * calcite_java::mth::cos(radians));
            if let Some(swet) = swet(mob) {
                swet.steering.y_rot = degrees % FULL_TURN as f32;
            }
        }
    }
}

/// `HuntGoal`: it goes for its target, and swallows whoever it runs into.
struct Hunt;

impl<'a> Goal<MobCtx<'a>> for Hunt {
    fn trace_name(&self) -> &'static str {
        "HuntGoal"
    }

    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Look])
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        let Some(target) = mob.target().filter(|_| !mob.carrying) else {
            return false;
        };
        let spared = mob.players.iter().any(|player| player.glimpse.id == target && (player.invulnerable || player.pacifies_swets));
        !spared && mob.glimpse(target).is_some_and(|target| target.alive)
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>) {
        let Some(target) = mob.target().and_then(|id| mob.glimpse(id)) else {
            return;
        };
        look_at_target(mob, &target);
        let y_rot = mob.me.body.rotation[0];
        set_direction(mob, y_rot, true);
        mob.controls.movement.set_wanted_movement(1.0);
        let [x, y, z] = target.position;
        let [half, height] = [f64::from(target.size[0]) / 2.0, f64::from(target.size[1])];
        let theirs = Aabb::new([x - half, y, z - half], [x + half, y + height, z + half]);
        if mob.me.body.area(mob.me.size).intersects(&theirs) {
            mob.effects.push(Effect::Aether(Box::new(AetherEffect::SwetSwallows(target.id))));
        }
    }
}

/// `SwetRandomDirectionGoal`: a slime's, but it turns round at a drop.
#[derive(Default)]
struct RandomDirection {
    degrees: f32,
    next_turn: i32,
}

impl RandomDirection {
    fn turn_later(&mut self, mob: &mut MobCtx<'_>) {
        self.next_turn = calcite_ai::adjusted_tick_delay(false, MIN_TURN_TIME + mob.random.next_int_bounded(TURN_TIME_SPREAD));
    }
}

impl<'a> Goal<MobCtx<'a>> for RandomDirection {
    fn trace_name(&self) -> &'static str {
        "SwetRandomDirectionGoal"
    }

    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Look])
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        let afloat = mob.wetness.contact.is_in_any() || mob.me.living.effects.has(calcite_data::effect_ids::LEVITATION);
        mob.target().is_none() && (mob.me.body.on_ground || afloat)
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>) {
        let ahead = f64::from(swet(mob).map_or(0.0, |swet| swet.steering.y_rot) * RADIANS);
        let [x, y, z] = mob.me.body.position;
        let [x, y, z] = [x - calcite_math::sin(ahead) * LOOK_AHEAD, y, z + calcite_math::cos(ahead) * LOOK_AHEAD].map(|axis| axis.floor() as i32);
        let safe = mob.me.world.levels[mob.me.level].height(HeightmapKind::WorldSurface, x, z) >= y - DROP;
        if !safe {
            self.turn_later(mob);
            self.degrees += 180.0;
        } else {
            self.next_turn -= 1;
            if self.next_turn <= 0 {
                self.turn_later(mob);
                self.degrees = mob.random.next_int_bounded(FULL_TURN) as f32;
            }
        }
        if let Some(swet) = swet(mob) {
            swet.steering.can_jump = safe;
        }
        set_direction(mob, self.degrees, false);
    }
}

/// `SwetKeepOnJumpingGoal`.
struct KeepOnJumping;

impl<'a> Goal<MobCtx<'a>> for KeepOnJumping {
    fn trace_name(&self) -> &'static str {
        "SwetKeepOnJumpingGoal"
    }

    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Jump, Flag::Move])
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        !mob.passenger && swet(mob).is_some_and(|swet| swet.steering.can_jump)
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>) {
        mob.controls.movement.set_wanted_movement(1.0);
    }
}

/// `SwetMoveControl.tick`.
pub fn steer(mob: &mut MobCtx<'_>) {
    let Some(swet) = swet(mob).filter(|swet| swet.friend().is_none()) else {
        return;
    };
    let (wanted, aggressive) = (swet.steering.y_rot, swet.steering.aggressive);
    if mob.controls.held || mob.controls.move_paused {
        return;
    }
    let y_rot = rotlerp(mob.me.y_rot(), wanted, MAX_TURN);
    mob.me.set_y_rot(y_rot);
    let y_rot = mob.me.y_rot();
    mob.me.set_y_head_rot(y_rot);
    mob.me.set_y_body_rot(y_rot);
    if mob.controls.movement.operation() != Operation::MoveTo {
        mob.me.set_zza(0.0);
        return;
    }
    mob.controls.movement.set_wait();
    let speed = (mob.controls.movement.speed_modifier() * mob.me.movement_speed()) as f32;
    mob.me.set_speed(speed);
    if !mob.me.body.on_ground {
        return;
    }
    let delay = mob.random.next_int_bounded(JUMP_DELAY_SPREAD) + MIN_JUMP_DELAY;
    let Some(swet) = self::swet(mob) else {
        return;
    };
    let due = swet.steering.jump_delay <= 0;
    swet.steering.jump_delay = match due {
        true if aggressive => delay / HUNTING_HASTE,
        true => delay,
        false => swet.steering.jump_delay - 1,
    };
    if due {
        mob.controls.jump.jump();
        play_jump_sound(mob);
    } else {
        mob.me.set_xxa(0.0);
        mob.me.set_zza(0.0);
        mob.me.set_speed(0.0);
    }
}

impl Game {
    /// A player's hand on a swet, which lets on whoever it takes for a friend.
    pub(in crate::game) fn swet_offered(&mut self, level: usize, id: i32, player: u128) {
        let friend = self.player_by_uuid(player).and_then(|connection| self.player(connection)).filter(|player| player.pacifies_swets());
        if let Some(rider) = friend.map(|player| player.entity_id()) {
            self.swet_swallows(level, id, rider);
        }
    }

    /// `Swet.consumePassenger`.
    pub(in crate::game) fn swet_swallows(&mut self, level: usize, id: i32, player: i32) {
        let Some(connection) = self.entities[level].player_connection(player) else {
            return;
        };
        let Some(motion) = self.player(connection).map(|player| player.server_delta()) else {
            return;
        };
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        let pitch = super::voice_pitch(entity);
        let sound = super::entity_sound(entity, ATTACK, ATTACK_VOLUME, pitch);
        entity.body.delta = motion;
        let living = &mob_mut(&mut entity.behavior).living;
        let rotation = [(0, living.y_rot_o), (1, living.x_rot_o)].map(|(axis, old)| {
            let now = entity.body.rotation[axis];
            (f64::from(now) + TURN_BACK * f64::from(calcite_java::mth::wrap_degrees(old - now))) as f32
        });
        if let Some(sound) = sound {
            self.play_footstep(level, &sound, HOSTILE, None);
        }
        if let Some(player) = self.player_mut(connection) {
            player.snap_rotation_in_vehicle(rotation);
        }
        self.start_player_riding(connection, id, Mounting::Command);
    }

    /// The last of `ConsumeGoal`'s leaps: whoever is in it falls, and it is gone.
    pub(in crate::game) fn swet_bursts(&mut self, level: usize, id: i32) {
        let Some((position, first)) = self.entities[level].get(id).map(|entity| (entity.body.position, entity.passengers.first().copied())) else {
            return;
        };
        match first.map(|first| (first, self.entities[level].player_connection(first))) {
            Some((_, Some(connection))) => self.stop_player_riding(connection),
            Some((first, None)) => self.dismount_entity(level, first, id),
            None => {}
        }
        self.apply_entity_effects(level, id, position, vec![Effect::ToTrackers(play::entity_event(id, DISSOLVE_EVENT)), Effect::Discard]);
    }

}

/// `getDismountLocationForPassenger` of one that isn't its friend: where the swet is.
pub fn drops_rider(entity: &Entity) -> bool {
    matches!(aether(entity), Some(Aether::Swet(swet)) if swet.prey())
}
