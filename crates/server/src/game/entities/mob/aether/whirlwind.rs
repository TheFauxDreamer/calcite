//! The whirlwinds: a passing wind that lifts whoever it meets, and the evil one, which stops where it finds a player.
//! Neither can be hurt, and each is gone after a while.

use calcite_ai::{CombatView, Flag, Flags, Goal, MobView, NearestAttackableTargetGoal, PlayerGlimpse, Prey, body_box};
use calcite_data::attribute_ids::MOVEMENT_SPEED;
use calcite_items::{ItemStack, Value};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;
use calcite_world::HeightmapKind;

use super::super::hurt::Place;
use super::super::interact::{Held, Interacted, Interactor, Swing};
use super::super::view::MobCtx;
use super::super::voice::sound_id;
use super::super::MobState;
use super::{Aether, AetherEffect, aether, aether_mut};
use crate::game::Game;
use crate::game::entities::{ENTITY_DIE, Entities, Member, game_event};
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::play::body::Footstep;
use crate::game::sounds::HOSTILE;
use crate::physics::Aabb;

pub const WHIRLWIND: &str = "aether:whirlwind";
pub const EVIL_WHIRLWIND: &str = "aether:evil_whirlwind";
const UNAFFECTED: &str = "aether:whirlwind_unaffected";
const DROP: &str = "aether:entity.whirlwind.drop";
const JUNK: &str = "aether:selectors/whirlwind_junk";
const EVIL_JUNK: &str = "aether:selectors/evil_whirlwind_junk";
const DYES: &str = "minecraft:dyes";
const DYE: &str = "minecraft:dye";
const COLOR: u8 = 16;
const ANGLE_KEY: &str = "Movement Angle";
const CURVE_KEY: &str = "Movement Curve";
const LIFE_KEY: &str = "Life Left";
const COLOR_KEY: &str = "Color";
const LIFE_SPREAD: i32 = 512;
const MIN_LIFE: i32 = 512;
const STUCK_STEP: i32 = 4;
const STUCK_TICKS: i32 = 40;
const BLOCKED_LIFE: i32 = 50;
const DROP_TICKS: i32 = 128;
const DROP_CHANCE: i32 = 4;
const DROP_LIFT: f64 = 1.0;
const DROP_VOLUME: f32 = 0.5;
const REACH: f64 = 2.5;
const TURN: f32 = 180.0;
const RADIANS: f32 = std::f32::consts::PI / 180.0;
/// About a degree, as the Java turns its angles.
const DEGREE: f64 = 0.0175;
const SEAT_SHARE: f64 = 0.6_f32 as f64;
const NEAR: f64 = 1.5;
const HIGH: f64 = 1.5;
/// `MapColor.DYE_TO_DEFAULT_COLOR`, in the dyes' order.
const COLORS: [i32; 16] = [16777215, 14188339, 11685080, 6724056, 15066419, 8375321, 15892389, 5000268, 10066329, 5013401, 8339378, 3361970, 6704179, 6717235, 10040115, 1644825];

pub struct Whirlwind {
    pub evil: bool,
    life_left: i32,
    drops_timer: i32,
    stuck_ticks: i32,
    angle: f32,
    curve: f32,
}

impl Whirlwind {
    pub fn new(evil: bool) -> Whirlwind {
        Whirlwind { evil, life_left: 0, drops_timer: 0, stuck_ticks: 0, angle: 0.0, curve: 0.0 }
    }
}

fn whirlwind(entity: &mut Entity) -> Option<&mut Whirlwind> {
    match aether_mut(entity)? {
        Aether::Whirlwind(whirlwind) => Some(whirlwind),
        _ => None,
    }
}

pub fn is_whirlwind(entity: &Entity) -> bool {
    matches!(aether(entity), Some(Aether::Whirlwind(_)))
}

pub fn constructed(mob: &mut MobState) {
    mob.selectors.goals.add_goal(2, Box::new(Move::default()));
    mob.selectors.targets.add_goal(2, Box::new(NearestAttackableTargetGoal::new(Prey::Players, false)));
}

/// `finalizeSpawn`, which leaves a mob's own out.
pub fn finalize_spawn(entity: &mut Entity) {
    let life = entity.random.next_int_bounded(LIFE_SPREAD) + MIN_LIFE;
    if let Some(whirlwind) = whirlwind(entity) {
        whirlwind.life_left = if whirlwind.evil { life / 2 } else { life };
    }
}

pub fn save(whirlwind: &Whirlwind, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
    put(ANGLE_KEY, Tag::Float(whirlwind.angle));
    put(CURVE_KEY, Tag::Float(whirlwind.curve));
    put(LIFE_KEY, Tag::Int(whirlwind.life_left));
    put(COLOR_KEY, Tag::Int(data.int(COLOR)));
}

pub fn load(whirlwind: &mut Whirlwind, tag: &Compound, data: &mut SynchedData) {
    if tag.get(ANGLE_KEY).is_some() {
        whirlwind.angle = tag.float(ANGLE_KEY).unwrap_or(0.0);
    }
    if tag.get(CURVE_KEY).is_some() {
        whirlwind.curve = tag.float(CURVE_KEY).unwrap_or(0.0);
    }
    if tag.get(LIFE_KEY).is_some() {
        whirlwind.life_left = tag.int(LIFE_KEY).unwrap_or(0);
    }
    if tag.get(COLOR_KEY).is_some() {
        data.set(COLOR, EntityValue::Int(tag.int(COLOR_KEY).unwrap_or(0)));
    }
}

/// `aiStep` before a mob's: a ceiling wears it down, and near a player it drops things now and then.
pub fn ai_step_start(entity: &mut Entity, targeting: bool, effects: &mut Vec<Effect>) {
    let under_ceiling = entity.body.collisions()[0] && !entity.body.vertical_collision_below;
    let Some(whirlwind) = whirlwind(entity) else {
        return;
    };
    if under_ceiling {
        whirlwind.stuck_ticks += STUCK_STEP;
    } else if whirlwind.stuck_ticks > 0 {
        whirlwind.stuck_ticks -= 1;
    }
    whirlwind.drops_timer += i32::from(targeting);
    if whirlwind.drops_timer < DROP_TICKS {
        return;
    }
    whirlwind.drops_timer = 0;
    if entity.random.next_int_bounded(DROP_CHANCE) == 0 {
        effects.push(Effect::Aether(Box::new(AetherEffect::WhirlwindDrops)));
    }
}

/// `aiStep` after a mob's: everything about is drawn in, which costs life where the wind is in a block.
pub fn ai_step_end(entity: &mut Entity, place: &Place, (store, players): (&Entities, &[PlayerGlimpse]), effects: &mut Vec<Effect>) {
    let mut area = entity.bounding_box();
    for axis in 0..3 {
        area.max[axis] += REACH;
    }
    let drawn: Vec<i32> = store
        .sections
        .search(&area)
        .into_iter()
        .filter(|&id| match players.iter().find(|player| player.glimpse.id == id) {
            Some(player) => {
                let [min, max] = body_box(player.glimpse.position, player.glimpse.size);
                !player.spectator && Aabb { min, max }.intersects(&area)
            }
            None => id != entity.id && store.get(id).is_some_and(|other| other.bounding_box().intersects(&area) && !calcite_data::tagged("minecraft:entity_type", UNAFFECTED, other.kind as u32)),
        })
        .collect();
    let blocked = !place.world.levels[place.level].block(entity.body.block_position()).is_air();
    if let Some(whirlwind) = whirlwind(entity) {
        if blocked {
            whirlwind.life_left -= BLOCKED_LIFE * drawn.len() as i32;
        }
        if whirlwind.stuck_ticks > STUCK_TICKS {
            whirlwind.life_left = 0;
        }
    }
    if !drawn.is_empty() {
        effects.push(Effect::Aether(Box::new(AetherEffect::WhirlwindDraws(drawn))));
    }
}

pub fn tick_end(entity: &mut Entity, effects: &mut Vec<Effect>) {
    let afloat = entity.in_any_fluid();
    let Some(whirlwind) = whirlwind(entity) else {
        return;
    };
    whirlwind.life_left -= 1;
    if whirlwind.life_left <= 0 || afloat {
        entity.removed = true;
        effects.push(Effect::Discard);
    }
}

/// `mobInteract`: a player in creative mode can dye a passing one.
pub fn interact(entity: &mut Entity, player: &Interactor) -> Option<Interacted> {
    if !player.creative || !calcite_data::tagged("minecraft:item", DYES, player.held.item) || !matches!(aether(entity)?, Aether::Whirlwind(whirlwind) if !whirlwind.evil) {
        return None;
    }
    let Some(Value::Enum(dye)) = player.held.component(DYE) else {
        return None;
    };
    entity.data.set(COLOR, EntityValue::Int(COLORS[usize::from(*dye)]));
    Some(Interacted { swing: Some(Swing::Predicted), held: Held::Kept, effects: Vec::new() })
}

/// `MoveGoal`: along a curve, back from the edge of whatever it passes over. An evil one stays by its target.
#[derive(Default)]
struct Move {
    angle: f32,
    curve: f32,
}

impl<'a> Goal<MobCtx<'a>> for Move {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move])
    }

    fn trace_name(&self) -> &'static str {
        "MoveGoal"
    }

    fn can_use(&mut self, _: &mut MobCtx<'a>) -> bool {
        true
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>) {
        let Some(Aether::Whirlwind(whirlwind)) = mob.aether.as_deref() else {
            return;
        };
        if self.angle == 0.0 {
            (self.angle, self.curve) = (whirlwind.angle, whirlwind.curve);
        }
        if whirlwind.evil && mob.target().is_some() {
            mob.me.body.delta = [0.0; 3];
            return;
        }
        let (position, delta) = (mob.me.body.position, mob.me.body.delta);
        let [x, y, z] = [0, 1, 2].map(|axis| (position[axis] + delta[axis]).floor() as i32);
        let surface = mob.me.world.levels[mob.me.level].height(HeightmapKind::WorldSurface, x, z);
        self.angle += if surface < y - mob.max_fall_distance() { TURN } else { self.curve };
        let attributes = &mut mob.me.living.attributes;
        attributes.ensure(MOVEMENT_SPEED);
        let speed = attributes.value(MOVEMENT_SPEED);
        let angle = f64::from(self.angle * RADIANS);
        mob.me.body.delta = [calcite_math::cos(angle) * speed, delta[1], calcite_math::sin(angle) * speed];
    }
}

impl Game {
    /// `spawnDrops`.
    pub(in crate::game) fn whirlwind_drops(&mut self, level: usize, id: i32) {
        let Some(entity) = self.entities[level].get(id) else {
            return;
        };
        let evil = matches!(aether(entity), Some(Aether::Whirlwind(whirlwind)) if whirlwind.evil);
        let middle = entity.body.block_position().map(|axis| f64::from(axis) + 0.5);
        let Some(([x, y, z], drops)) = self.roll_produce(level, id, if evil { EVIL_JUNK } else { JUNK }, &ItemStack::empty()) else {
            return;
        };
        for drop in drops {
            let sound = Footstep { sound: sound_id(DROP).into(), volume: DROP_VOLUME, pitch: 1.0, position: middle };
            self.play_footstep(level, &sound, HOSTILE, None);
            self.spawn_at_location(level, drop, [x, y + DROP_LIFT, z]);
        }
    }

    /// `kill`, which hurts nothing.
    pub(in crate::game) fn whirlwind_killed(&mut self, level: usize, id: i32) {
        let Some((position, event)) = self.entities[level].get(id).map(|entity| (entity.body.position, game_event(entity, ENTITY_DIE))) else {
            return;
        };
        self.remove_killed(level, id);
        self.apply_entity_effects(level, id, position, vec![event]);
    }

    pub(in crate::game) fn whirlwind_draws(&mut self, level: usize, id: i32, drawn: &[i32]) {
        for &other in drawn {
            let Some(at) = self.entities[level].get(id).map(|entity| entity.body.position) else {
                return;
            };
            self.whirlwind_draws_one(level, at, other);
        }
    }

    /// What one tick of a whirlwind does to one of those about it: around it if they are close, else towards it.
    fn whirlwind_draws_one(&mut self, level: usize, wind: [f64; 3], id: i32) {
        let Some(member) = self.entities[level].member(id) else {
            return;
        };
        let found = match member {
            Member::Player(connection) => self.player(connection).map(|player| {
                let position = player.position();
                (position, player.server_delta(), position[1] + f64::from(player.dimensions(&self.shared).height))
            }),
            Member::Entity(id) => {
                let game_time = self.shared.world.levels[level].game_time();
                let store = &self.entities[level];
                store.get(id).and_then(|entity| Some((entity.body.position, entity.body.delta, store.first_seat(id, game_time)?[1])))
            }
        };
        let Some((position, delta, seat)) = found else {
            return;
        };
        let (x, z) = (f64::from(position[0] as f32), f64::from(position[2] as f32));
        let above = f64::from(position[1] as f32) - seat * SEAT_SHARE - wind[1];
        let gap = [0, 1, 2].map(|axis| (wind[axis] - position[axis]) as f32);
        let mut distance = f64::from((gap[0] * gap[0] + gap[1] * gap[1] + gap[2] * gap[2]).sqrt());
        let bearing = calcite_math::atan2(wind[0] - x, wind[2] - z) / DEGREE;
        let close = distance <= NEAR + above;
        let motion = if close {
            let rise = if above > HIGH {
                distance += above * 1.5;
                -0.45 + above * 0.35
            } else {
                0.125
            };
            let around = DEGREE * (bearing + 160.0);
            [-calcite_math::cos(around) * (distance + 0.25) * 0.1, rise, calcite_math::sin(around) * (distance + 0.25) * 0.1]
        } else {
            let towards = DEGREE * bearing;
            [delta[0] + calcite_math::sin(towards) * 0.01, delta[1] + delta[1], delta[2] + calcite_math::cos(towards) * 0.01]
        };
        match member {
            Member::Player(connection) => {
                if let Some(player) = self.player_mut(connection) {
                    player.set_motion(motion);
                    if close {
                        player.reset_fall_distance();
                    }
                }
            }
            Member::Entity(id) => {
                let Some(entity) = self.entities[level].get_mut(id) else {
                    return;
                };
                entity.body.delta = motion;
                if close {
                    entity.body.reset_fall();
                }
                if close && is_whirlwind(entity) {
                    self.discard_entity(level, id);
                }
            }
        }
    }
}
