//! `Sentry`: a stone cube of the Bronze Dungeon that wakes near a player and blows up at whoever it touches.

use calcite_ai::{CubeAttackGoal, CubeFloatGoal, CubeKeepOnJumpingGoal, CubeRandomDirectionGoal, Flags, Goal, NearestAttackableTargetGoal, PlayerGlimpse, Prey};
use calcite_data::damage_type_ids::MOB_ATTACK;
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::{self, EntityValue, SimpleParticles};
use calcite_random::RandomSource;

use super::super::view::MobCtx;
use super::super::{MobState, alive};
use super::{Aether, aether_mut};
use crate::game::Game;
use crate::game::commands::Target;
use crate::game::entities::data::{SILENT, SynchedData};
use crate::game::entities::entity::Entity;
use crate::game::entities::Member;
use crate::game::entities::tick::Effect;
use crate::game::explosion::{Explosion, Interaction, Source};
use crate::game::play::DamageSource;
use crate::game::sounds::HOSTILE;
use crate::messages::ConnectionId;
use crate::world::explosion::Calculator;

pub const SENTRY: &str = "aether:sentry";
pub const SIZE: i32 = 1;
/// Its squish and its jump each have the other's name.
pub const SQUISH: &str = "aether:entity.sentry.jump";
const JUMP: &str = "aether:entity.sentry.squish";
const EXPLODE: &str = "minecraft:entity.generic.explode";
const EMITTER: &str = "minecraft:explosion_emitter";
const AWAKE: u8 = 19;
const SPOT_RANGE: f64 = 8.0;
const WAKE_TIME: i32 = 24;
const TARGET_INTERVAL: i32 = 10;
const TARGET_HEIGHT: f64 = 4.0;
const JUMP_DELAY_SPREAD: i32 = 20;
const MIN_JUMP_DELAY: i32 = 10;
const PITCH_SPREAD: f32 = 0.2;
const JUMP_PITCH: f32 = 1.4;
const TOUCH_SQR: f64 = 1.5;
const TOUCH_DAMAGE: f32 = 1.0;
const FUSE: i32 = 20;
const SHOVE: [f64; 3] = [0.3, 0.4, 0.3];
const SMOKE_EVENT: u8 = 70;
const EMITTER_SPEED: f32 = 0.5;

#[derive(Default)]
pub struct Sentry {
    pub landed: bool,
    time_spotted: i32,
}

pub fn constructed(mob: &mut MobState) {
    let goals = &mut mob.selectors.goals;
    goals.add_goal(1, Box::new(Awake { goal: CubeFloatGoal, name: "SentryFloatGoal" }));
    goals.add_goal(2, Box::new(Awake { goal: CubeAttackGoal::default(), name: "SentryAttackGoal" }));
    goals.add_goal(3, Box::new(Awake { goal: CubeRandomDirectionGoal::default(), name: "SentryRandomDirectionGoal" }));
    goals.add_goal(5, Box::new(Awake { goal: CubeKeepOnJumpingGoal, name: "SentryKeepOnJumpingGoal" }));
    let players = NearestAttackableTargetGoal::with(Prey::Players, TARGET_INTERVAL, true, None).within_height(TARGET_HEIGHT);
    mob.selectors.targets.add_goal(1, Box::new(players));
    mob.navigation.path.set_can_float(true);
}

pub fn save(sentry: &Sentry, put: &mut impl FnMut(&str, Tag)) {
    put("Size", Tag::Int(SIZE - 1));
    put("wasOnGround", Tag::Byte(i8::from(sentry.landed)));
}

pub fn load(sentry: &mut Sentry, tag: &Compound) {
    sentry.landed = tag.boolean("wasOnGround").unwrap_or(false);
}

pub fn is_sentry(entity: &Entity) -> bool {
    matches!(super::aether(entity), Some(Aether::Sentry(_)))
}

pub fn awake(data: &SynchedData) -> bool {
    data.boolean(AWAKE)
}

/// `tick` before a cube's own: it wakes once a player has been near for long enough.
pub fn tick_start(entity: &mut Entity, players: &[PlayerGlimpse]) {
    let position = entity.body.position;
    let spotted = players.iter().any(|player| !player.spectator && player.glimpse.distance_to_sqr(position) < SPOT_RANGE * SPOT_RANGE);
    let awake = awake(&entity.data);
    let Some(Aether::Sentry(sentry)) = aether_mut(entity) else {
        return;
    };
    let wakes = spotted && (awake || sentry.time_spotted >= WAKE_TIME);
    if spotted && !awake {
        sentry.time_spotted += 1;
    }
    entity.data.set(AWAKE, EntityValue::Bool(wakes));
}

pub fn jump_delay(random: &mut impl RandomSource) -> i32 {
    random.next_int_bounded(JUMP_DELAY_SPREAD) + MIN_JUMP_DELAY
}

pub fn play_jump_sound(mob: &mut MobCtx<'_>) {
    let pitch = ((mob.random.next_float() - mob.random.next_float()) * PITCH_SPREAD + 1.0) * JUMP_PITCH;
    super::own_sound(mob, JUMP, super::cube::volume(SIZE), pitch);
}

/// A cube's goal, for a sentry that is awake.
struct Awake<G> {
    goal: G,
    name: &'static str,
}

impl<'a, G: Goal<MobCtx<'a>>> Goal<MobCtx<'a>> for Awake<G> {
    fn trace_name(&self) -> &'static str {
        self.name
    }

    fn flags(&self) -> Flags {
        self.goal.flags()
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        awake(mob.data) && self.goal.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        awake(mob.data) && self.goal.can_continue_to_use(mob)
    }

    fn requires_update_every_tick(&self) -> bool {
        self.goal.requires_update_every_tick()
    }

    fn start(&mut self, mob: &mut MobCtx<'a>) {
        self.goal.start(mob);
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>) {
        self.goal.stop(mob);
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>) {
        self.goal.tick(mob);
    }
}

impl Game {
    /// `Sentry.playerTouch`.
    pub(in crate::game) fn sentry_touches_player(&mut self, level: usize, sentry: i32, connection: ConnectionId) {
        if self.player(connection).is_none_or(|player| player.is_creative() || player.is_spectator()) {
            return;
        }
        self.sentry_explodes_at(level, sentry, Member::Player(connection));
        self.player_suffers(connection, |player, arena| player.send_touched_health(arena));
    }

    /// `Sentry.explodeAt`: whoever comes too close to one that is awake is hurt, and then it blows up.
    pub(in crate::game) fn sentry_explodes_at(&mut self, level: usize, id: i32, victim: Member) {
        let Some(sentry) = self.entities[level].get(id).filter(|sentry| !sentry.removed && awake(&sentry.data)) else {
            return;
        };
        let (center, primed, silent) = (sentry.body.position, sentry.tick_count > FUSE, sentry.data.boolean(SILENT));
        let (source, owner) = (Source::of(sentry), sentry.uuid);
        let close = self.member_position(level, victim).is_some_and(|at| (0..3).map(|axis| (at[axis] - center[axis]).powi(2)).sum::<f64>() < TOUCH_SQR);
        if !close || !self.cube_sees(level, id, Target::of(level, victim)) {
            return;
        }
        let Some(culprit) = self.mob_culprit(level, id) else {
            return;
        };
        let damage = DamageSource {
            kind: MOB_ATTACK.get(),
            causing: Some(culprit.clone()),
            direct: Some(culprit),
            position: None,
            projectile_motion: None,
            burning_arrow: None,
        };
        if !self.hurt_member(level, victim, &damage, TOUCH_DAMAGE) || !primed || !self.entities[level].get(id).is_some_and(alive) {
            return;
        }
        let struck = match victim {
            Member::Player(connection) => self.player(connection).map(|player| player.entity_id()),
            Member::Entity(id) => Some(id),
        };
        if let Some(struck) = struck {
            self.push_member(level, struck, SHOVE);
        }
        self.explode(level, Explosion {
            center,
            radius: 1.0,
            fire: false,
            interaction: Interaction::Mob,
            calculator: Calculator::Default,
            source: Some(source),
            owner: Some(owner),
            silent,
            damage: None,
            wind: None,
            shaped: None,
        });
        let Some(sentry) = self.entities[level].get_mut(id) else {
            return;
        };
        let pitch = super::voice_pitch(sentry);
        if let Some(sound) = super::entity_sound(sentry, EXPLODE, 1.0, pitch) {
            self.play_footstep(level, &sound, HOSTILE, None);
        }
        self.apply_entity_effects(level, id, center, vec![Effect::ToTrackers(play::entity_event(id, SMOKE_EVENT))]);
        let emitter = SimpleParticles { particle: calcite_data::particle_id(EMITTER), position: center, spread: [0.0; 3], speed: [EMITTER_SPEED; 3], count: 1 };
        self.send_nearby_particles(level, center, &emitter);
        self.post_attack_effects(level, victim, &damage);
        self.apply_entity_effects(level, id, center, vec![Effect::Discard]);
    }
}
