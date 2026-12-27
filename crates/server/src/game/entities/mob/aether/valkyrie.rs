//! `AbstractValkyrie` and `Valkyrie`: a fighter that leaps at whoever has hurt it most and now and then appears beside
//! them. One that nobody provoked only talks.

use calcite_ai::{
    Aggro, AggroView, CombatView, Flag, Flags, Goal, HurtByTargetGoal, LookAtPlayerGoal, MeleeAttackGoal, MobView, MostDamageTargetGoal, MoveStyle, NearestAttackableTargetGoal, Prey, RandomStrollGoal,
    ResetUniversalAngerTargetGoal, look_at_rotation,
};
use calcite_data::attribute_ids::GRAVITY;
use calcite_nbt::Tag;
use calcite_protocol::play::{self, EntityValue};
use calcite_random::RandomSource;

use super::super::fauna::Anger;
use super::super::hostility::checked_target;
use super::super::interact::{Interacted, Interactor};
use super::super::view::MobCtx;
use super::super::{MobState, health};
use super::{Aether, AetherEffect, aether, aether_mut};
use crate::game::Game;
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::play::DamageSource;
use crate::game::sounds::HOSTILE;
use crate::game::text::Text;
use crate::world::interaction::has_tag;

pub const VALKYRIE: &str = "aether:valkyrie";
const TELEPORTABLE_ON: &str = "aether:valkyrie_teleportable_on";
const MEDAL: &str = "aether:victory_medal";
const INTERACT: &str = "aether:entity.valkyrie.interact";
const DIALOG: &str = "gui.aether.valkyrie.dialog";
const ON_GROUND: u8 = 16;
pub const EXPLOSION_EVENT: u8 = 70;
const AIR_SHARE: f32 = 0.216;
const CALM_DOWN: f64 = 1.0;
const MELEE_SPEED: f64 = 0.65;
const STROLL_SPEED: f64 = 0.5;
const LOOK_DISTANCE: f32 = 8.0;
const LOOK_PROBABILITY: f32 = 8.0;
const LUNGE_SPEED: f64 = 0.65;
const LUNGE_COOLDOWN: i32 = 30;
const LUNGE_BELOW: f64 = 0.2;
const LUNGE_REACH: f32 = 16.0;
const LUNGE_DROP: f64 = 0.1;
const LUNGE_PUSH: f64 = 0.3;
const FLYING_TICKS: i32 = 8;
const GLIDE_OF_GRAVITY: f64 = -0.625;
const GLIDE_SPEED: f64 = -0.275;
const TELEPORT_TICKS: i32 = 450;
const TELEPORT_HEAD_START: i32 = 200;
const TELEPORT_REST: i32 = 40;
const TELEPORT_RETRY: i32 = 20;
const TELEPORT_DISTANCE: f64 = 3.0;
const TELEPORT_DROP: i32 = 4;
const NORMAL_MIN: f32 = 1.0E-4;
const ANGER_INTERVAL: i32 = 10;
const FALL_CHANGE: (f64, f64) = (0.07, 0.09);
const FALL_LIFT: f64 = 0.0225;
const LINES: i32 = 3;
const CHAT_TICKS: i32 = 60;
const HALF_TURN: f32 = 180.0;
const MANY_MEDALS: i32 = 10;
const SOME_MEDALS: i32 = 5;
const DEGREES: f32 = 180.0 / std::f32::consts::PI;

/// What a valkyrie and their queen both keep of their flight and their foes.
#[derive(Default)]
pub struct Flight {
    lunge_cooldown: i32,
    last_motion_y: f64,
    pub aggro: Aggro,
}

pub struct Valkyrie {
    pub flight: Flight,
    pub anger: Anger,
    chat_timer: i32,
}

impl Default for Valkyrie {
    fn default() -> Valkyrie {
        Valkyrie { flight: Flight::default(), anger: Anger { endless: true, ..Anger::default() }, chat_timer: 0 }
    }
}

/// What makes a valkyrie speak to a player.
pub enum Speech {
    /// A player's hand on it, which holds so many victory medals, if it holds any.
    Greets { player: u128, medals: Option<i32> },
    /// A player struck it.
    Provoked(u128),
    Slain(u128),
    /// It struck someone, by entity id.
    Struck(i32),
}

fn speaks(speech: Speech) -> Effect {
    Effect::Aether(Box::new(AetherEffect::ValkyrieSpeaks(speech)))
}

fn flight_mut(entity: &mut Entity) -> Option<&mut Flight> {
    aether_mut(entity)?.flight_mut()
}

fn valkyrie_mut(entity: &mut Entity) -> Option<&mut Valkyrie> {
    match aether_mut(entity)? {
        Aether::Valkyrie(valkyrie) => Some(valkyrie),
        _ => None,
    }
}

/// The goals of any valkyrie.
pub fn constructed_flying(mob: &mut MobState) {
    let goals = &mut mob.selectors.goals;
    goals.add_goal(1, Box::new(Teleport { timer: None }));
    goals.add_goal(4, Box::new(MeleeAttackGoal::new(MELEE_SPEED, true)));
    goals.add_goal(5, Box::new(RandomStrollGoal::water_avoiding(STROLL_SPEED)));
    goals.add_goal(7, Box::new(LookAtPlayerGoal::with(LOOK_DISTANCE, LOOK_PROBABILITY, false)));
    let targets = &mut mob.selectors.targets;
    targets.add_goal(1, Box::new(MostDamageTargetGoal::new(CALM_DOWN)));
    targets.add_goal(2, Box::new(HurtByTargetGoal::new()));
    mob.controls.movement.style = MoveStyle::Advancing;
}

pub fn constructed(mob: &mut MobState) {
    constructed_flying(mob);
    mob.selectors.goals.add_goal(3, Box::new(Lunge { speed: LUNGE_SPEED, cooldown: LUNGE_COOLDOWN, flying_ticks: 0 }));
    let targets = &mut mob.selectors.targets;
    targets.add_goal(3, Box::new(NearestAttackableTargetGoal::angry(Prey::Players, ANGER_INTERVAL, false)));
    targets.add_goal(4, Box::new(ResetUniversalAngerTargetGoal::new(false)));
}

fn set_on_ground(data: &mut SynchedData, on_ground: bool) {
    data.set(ON_GROUND, EntityValue::Bool(on_ground));
}

pub fn tick_end(entity: &mut Entity) {
    if entity.body.on_ground {
        set_on_ground(&mut entity.data, true);
    }
    let Some(flight) = flight_mut(entity) else {
        return;
    };
    flight.lunge_cooldown -= i32::from(flight.lunge_cooldown > 0);
    if valkyrie_mut(entity).is_some() {
        fall_softly(entity, FALL_LIFT);
    }
}

/// How much of a fall's gain is taken back each tick.
pub fn fall_softly(entity: &mut Entity, lift: f64) {
    let (on_ground, motion_y) = (entity.body.on_ground, entity.body.delta[1]);
    let Some(flight) = flight_mut(entity) else {
        return;
    };
    let change = (motion_y - flight.last_motion_y).abs();
    if !on_ground && change > FALL_CHANGE.0 && change < FALL_CHANGE.1 {
        entity.body.delta[1] += lift;
    }
}

/// `travel` before a mob's.
pub fn before_travel(entity: &mut Entity) {
    let motion_y = entity.body.delta[1];
    if let Some(flight) = flight_mut(entity) {
        flight.last_motion_y = motion_y;
    }
}

/// `jumpFromGround` after a mob's.
pub fn jumped(data: &mut SynchedData) {
    set_on_ground(data, false);
}

/// `getFlyingSpeed`.
pub fn air_speed(entity: &Entity) -> f32 {
    super::super::state(entity).map_or(0.0, |mob| mob.living.speed) * AIR_SHARE
}

/// `customServerAiStep` after a mob's.
pub fn custom_server_ai_step(mob: &mut MobCtx<'_>) {
    if let Some(Aether::Valkyrie(valkyrie)) = mob.aether.as_deref_mut() {
        valkyrie.chat_timer -= i32::from(valkyrie.chat_timer > 0);
    }
}

/// `mobInteract`, which leaves the rest to what the player holds.
pub fn interact(player: &Interactor) -> Interacted {
    let mut done = Interacted::pass();
    if player.main_hand {
        let medals = (calcite_data::entry_id("minecraft:item", MEDAL) == Some(player.held.item)).then_some(player.held.count);
        done.effects.push(speaks(Speech::Greets { player: player.uuid, medals }));
    }
    done
}

/// `hurtServer` after a mob's: whoever hurt it is remembered, and a player hears of it.
pub fn after_hurt(entity: &mut Entity, source: &DamageSource, (amount, hurt): (f32, bool), effects: &mut Vec<Effect>) {
    if hurt
        && let Some(attacker) = source.causing.as_ref().filter(|causing| causing.living())
        && let Some(flight) = flight_mut(entity)
    {
        flight.aggro.add(attacker.entity_id, f64::from(amount));
    }
    if valkyrie_mut(entity).is_some()
        && let Some(player) = source.player_cause()
    {
        effects.push(speaks(Speech::Provoked(player)));
    }
}

/// `doHurtTarget` after a mob's.
pub fn struck(target: i32) -> Effect {
    speaks(Speech::Struck(target))
}

/// `die` before a mob's.
pub fn died(entity: &Entity, source: &DamageSource, effects: &mut Vec<Effect>) {
    effects.extend(source.player_cause().map(|player| speaks(Speech::Slain(player))));
    effects.push(explosion(entity.id));
}

pub fn explosion(id: i32) -> Effect {
    Effect::ToTrackers(play::entity_event(id, EXPLOSION_EVENT))
}

/// `lookAt`, all the way at once.
pub fn face(entity: &mut Entity, seen: &calcite_ai::Glimpse) {
    let eye_y = entity.body.position[1] + f64::from(entity.size().eye_height);
    entity.body.rotation = look_at_rotation(entity.body.position, eye_y, seen, entity.body.rotation, HALF_TURN);
}

impl AggroView for MobCtx<'_> {
    fn take_aggro(&mut self) -> Aggro {
        self.aether.as_deref_mut().and_then(Aether::aggro_mut).map(std::mem::take).unwrap_or_default()
    }

    fn keep_aggro(&mut self, aggro: Aggro) {
        if let Some(kept) = self.aether.as_deref_mut().and_then(Aether::aggro_mut) {
            *kept = aggro;
        }
    }
}

/// `ValkyrieTeleportGoal`.
struct Teleport {
    /// Drawn when the mob first thinks.
    timer: Option<i32>,
}

impl<'a> Goal<MobCtx<'a>> for Teleport {
    fn flags(&self) -> Flags {
        Flags::NONE
    }

    fn trace_name(&self) -> &'static str {
        "ValkyrieTeleportGoal"
    }

    fn can_use(&mut self, _: &mut MobCtx<'a>) -> bool {
        true
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>) {
        let timer = *self.timer.get_or_insert_with(|| mob.random.next_int_bounded(TELEPORT_HEAD_START));
        self.timer = Some(timer + 1);
        if timer < TELEPORT_TICKS {
            return;
        }
        let around = mob.target().and_then(|id| mob.glimpse(id)).is_some_and(|target| teleport_around(mob, target.position));
        self.timer = Some(if around { mob.random.next_int_bounded(TELEPORT_REST) } else { timer + 1 - TELEPORT_RETRY });
    }
}

/// `teleportAroundTarget`.
fn teleport_around(mob: &mut MobCtx<'_>, target: [f64; 3]) -> bool {
    let (x, z) = (mob.random.next_float() - 0.5, mob.random.next_float() - 0.5);
    let length = (x * x + z * z).sqrt();
    let [x, z] = if length < NORMAL_MIN { [0.0; 2] } else { [x / length, z / length] };
    if let Some(Aether::Queen(queen)) = mob.aether.as_deref() {
        let to = super::queen::around(&queen.boss, target, [x, z]);
        return teleport(mob, to);
    }
    let to = [target[0] + f64::from(x) * TELEPORT_DISTANCE, target[1], target[2] + f64::from(z) * TELEPORT_DISTANCE];
    on_temple_floor(mob, to) && teleport(mob, to)
}

/// Whether what lies under `to` is the floor of a silver dungeon, which all but the queen keep to.
fn on_temple_floor(mob: &MobCtx<'_>, to: [f64; 3]) -> bool {
    let level = &mob.me.world.levels[mob.me.level];
    let mut floor = to.map(|axis| axis.floor() as i32);
    let mut dropped = 0;
    while floor[1] > level.min_y() && !level.block(floor).is_solid() && dropped <= TELEPORT_DROP {
        floor[1] -= 1;
        dropped += 1;
    }
    has_tag(level.block(floor), TELEPORTABLE_ON)
}

/// `teleport`.
pub fn teleport(mob: &mut MobCtx<'_>, to: [f64; 3]) -> bool {
    let mut effects = Vec::new();
    let moved = mob.blink().random_teleport(to, &mut effects);
    mob.effects.extend(effects);
    if moved {
        let id = mob.id;
        mob.effects.push(explosion(id));
    }
    moved
}

/// `LungeGoal`: at the top of its leap it throws itself at its target and glides there.
pub struct Lunge {
    pub speed: f64,
    pub cooldown: i32,
    pub flying_ticks: i32,
}

impl<'a> Goal<MobCtx<'a>> for Lunge {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move])
    }

    fn trace_name(&self) -> &'static str {
        "LungeGoal"
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        !mob.me.body.on_ground && mob.aether.as_deref_mut().and_then(Aether::flight_mut).is_some_and(|flight| flight.lunge_cooldown <= 0)
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>) {
        let Some(target) = mob.target().and_then(|id| mob.glimpse(id)) else {
            return;
        };
        let last_motion_y = mob.aether.as_deref_mut().and_then(Aether::flight_mut).map_or(0.0, |flight| flight.last_motion_y);
        let mut motion_y = mob.me.body.delta[1];
        let position = mob.me.body.position;
        let [xd, yd, zd] = [0, 1, 2].map(|axis| (position[axis] - target.position[axis]) as f32);
        if motion_y < LUNGE_BELOW && last_motion_y >= LUNGE_BELOW && (xd * xd + yd * yd + zd * zd).sqrt() <= LUNGE_REACH {
            motion_y -= LUNGE_DROP;
            let angle = calcite_math::atan2(target.position[0] - position[0], target.position[2] - position[2]);
            mob.me.body.delta = [calcite_math::sin(angle) * LUNGE_PUSH, motion_y, calcite_math::cos(angle) * LUNGE_PUSH];
            mob.me.body.rotation[0] = angle as f32 * DEGREES;
            self.flying_ticks = FLYING_TICKS;
        }
        if self.flying_ticks > 0 {
            self.flying_ticks -= 1;
            let attributes = &mut mob.me.living.attributes;
            attributes.ensure(GRAVITY);
            let glide = (attributes.value(GRAVITY) * GLIDE_OF_GRAVITY).max(GLIDE_SPEED);
            if motion_y < glide {
                mob.me.body.delta[1] = glide;
                mob.synched.push((ON_GROUND, EntityValue::Bool(false)));
            }
        }
        mob.controls.movement.set_wanted_position(target.position, self.speed);
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>) {
        if let Some(flight) = mob.aether.as_deref_mut().and_then(Aether::flight_mut) {
            flight.lunge_cooldown = self.cooldown;
        }
    }
}

impl Game {
    pub(in crate::game) fn valkyrie_speaks(&mut self, level: usize, id: i32, speech: Speech) {
        match speech {
            Speech::Greets { player, medals } => self.valkyrie_greets(level, id, player, medals),
            Speech::Provoked(player) => {
                let peaceful = self.shared.world.difficulty == 0;
                let alive = self.entities[level].get(id).is_some_and(|entity| health(&entity.data) > 0.0);
                if !peaceful && alive && !self.valkyrie_targets(level, id) {
                    self.valkyrie_says(level, id, player, "attack", Vec::new());
                }
            }
            Speech::Slain(player) => self.valkyrie_says(level, id, player, "defeated", Vec::new()),
            Speech::Struck(target) => {
                let Some(player) = self.entities[level].player_connection(target).and_then(|connection| self.player(connection)) else {
                    return;
                };
                if player.health() > 0.0 {
                    return;
                }
                let (uuid, name) = (player.uuid(), player.display_name(&self.scoreboard));
                self.valkyrie_says(level, id, uuid, "playerdeath", vec![name]);
            }
        }
    }

    fn valkyrie_targets(&self, level: usize, id: i32) -> bool {
        let store = &self.entities[level];
        store.get(id).is_some_and(|entity| checked_target(entity, (store, &self.player_glimpses(level)), self.shared.world.difficulty).is_some())
    }

    /// One of the lines it has for the occasion.
    fn valkyrie_says(&mut self, level: usize, id: i32, player: u128, occasion: &str, args: Vec<Tag>) {
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        let line = entity.random.next_int_bounded(LINES) + 1;
        self.valkyrie_tells(player, &format!("{DIALOG}.{occasion}.{line}"), args);
    }

    fn valkyrie_tells(&self, player: u128, key: &str, args: Vec<Tag>) {
        if let Some(connection) = self.player_by_uuid(player) {
            self.tell_player(connection, &Text::translatable(key, args).into_tag());
        }
    }

    fn valkyrie_greets(&mut self, level: usize, id: i32, player: u128, medals: Option<i32>) {
        if self.valkyrie_targets(level, id) {
            return;
        }
        let Some(seen) = self.player_by_uuid(player).and_then(|connection| self.player(connection)).map(|player| self.player_glimpse(player).glimpse) else {
            return;
        };
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        face(entity, &seen);
        let Some(valkyrie) = valkyrie_mut(entity).filter(|valkyrie| valkyrie.chat_timer <= 0) else {
            return;
        };
        valkyrie.chat_timer = CHAT_TICKS;
        let key = match medals {
            Some(MANY_MEDALS..) => format!("{DIALOG}.medal.1"),
            Some(SOME_MEDALS..) => format!("{DIALOG}.medal.2"),
            Some(_) => format!("{DIALOG}.medal.3"),
            None => format!("{DIALOG}.{}", entity.random.next_int_bounded(LINES) + 1),
        };
        let pitch = super::voice_pitch(entity);
        let sound = super::entity_sound(entity, INTERACT, 1.0, pitch);
        self.valkyrie_tells(player, &key, Vec::new());
        if let Some(sound) = sound {
            self.play_footstep(level, &sound, HOSTILE, None);
        }
    }
}

/// Whether the mob is a valkyrie or their queen.
pub fn flies(entity: &Entity) -> bool {
    matches!(aether(entity), Some(Aether::Valkyrie(_) | Aether::Queen(_)))
}
