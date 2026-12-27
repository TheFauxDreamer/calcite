//! `ValkyrieQueen`: the mistress of the Silver Dungeon, who talks to whoever finds her, takes ten medals to be fought,
//! and then fights as her valkyries do, with thunder besides.

use calcite_ai::{CombatView, Flag, Flags, Goal, MobView, NearestAttackableTargetGoal, Prey};
use calcite_data::Direction;
use calcite_data::damage_tags::BYPASSES_INVULNERABILITY;
use calcite_data::game_rule_ids::MOB_GRIEFING;
use calcite_nbt::{Compound, Tag};
use calcite_protocol::Reader;
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use super::super::hurt::Place;
use super::super::interact::{Held, Interacted, Interactor, Swing};
use super::super::view::MobCtx;
use super::super::{MobState, health, hostility, mob_mut};
use super::boss::{self, Boss, Voice};
use super::valkyrie::{self, Flight, Lunge};
use super::{Aether, AetherEffect, aether, aether_mut, names};
use crate::game::Game;
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::Entity;
use crate::game::entities::projectile::Throwable;
use crate::game::entities::tick::Effect;
use crate::game::play::{DamageSource, SwingAnimation};
use crate::game::text::Text;
use crate::messages::ConnectionId;
use crate::modded::aether::player::payload;
use crate::physics::Aabb;

pub const VALKYRIE_QUEEN: &str = "aether:valkyrie_queen";
pub const BOSS_NAME: u8 = 18;
const READY: u8 = 17;
const UNBREAKABLE: &str = "aether:valkyrie_queen_unbreakable";
const INTERACT: &str = "aether:entity.valkyrie_queen.interact";
const MEDAL: &str = "aether:victory_medal";
const DIALOGUE: &str = "aether:open_valkyrie_queen_dialogue";
const DIALOG: &str = "gui.aether.queen.dialog";
const MEDALS: i32 = 10;
const LUNGE_SPEED: f64 = 0.65;
const TARGET_INTERVAL: i32 = 10;
const FALL_LIFT: f64 = 0.055;
const TELEPORT_DISTANCE: f64 = 7.0;
const TALKS_WITHIN_SQR: f64 = 64.0;
const LOOK_TICKS: i32 = 40;
const STUCK_TICKS: i32 = 75;
const THUNDER_TICKS: i32 = 450;
const THUNDER_REST: i32 = 40;
const THUNDER_REACH: f32 = 28.0;
const MAIN_HAND: i32 = 0;
const BOUNDS: [&str; 6] = ["DungeonBoundsMinX", "DungeonBoundsMinY", "DungeonBoundsMinZ", "DungeonBoundsMaxX", "DungeonBoundsMaxY", "DungeonBoundsMaxZ"];
const BY_YAW: [Direction; 4] = [Direction::South, Direction::West, Direction::North, Direction::East];

pub struct Queen {
    pub boss: Boss,
    pub flight: Flight,
    /// The whole of her dungeon, which her room is only a part of.
    pub bounds: Option<Aabb>,
    conversing: Option<u128>,
    /// Whether clients are still to hear how she was struck, which breaks off a talk.
    shaken: bool,
}

impl Default for Queen {
    fn default() -> Queen {
        Queen { boss: Boss::new("Valkyrie Queen"), flight: Flight::default(), bounds: None, conversing: None, shaken: false }
    }
}

fn queen_mut(entity: &mut Entity) -> Option<&mut Queen> {
    match aether_mut(entity)? {
        Aether::Queen(queen) => Some(queen),
        _ => None,
    }
}

fn queen(entity: &Entity) -> Option<&Queen> {
    match aether(entity)? {
        Aether::Queen(queen) => Some(queen),
        _ => None,
    }
}

pub fn is_queen(entity: &Entity) -> bool {
    queen(entity).is_some()
}

fn ready(data: &SynchedData) -> bool {
    data.boolean(READY)
}

pub fn constructed(mob: &mut MobState) {
    valkyrie::constructed_flying(mob);
    let goals = &mut mob.selectors.goals;
    goals.add_goal(1, Box::new(Talk));
    goals.add_goal(1, Box::new(GetUnstuck { stuck: 0 }));
    goals.add_goal(2, Box::new(CallThunder { time: 0 }));
    goals.add_goal(3, Box::new(Lunge { speed: LUNGE_SPEED, cooldown: 0, flying_ticks: 0 }));
    mob.selectors.targets.add_goal(3, Box::new(Hunt(NearestAttackableTargetGoal::with(Prey::Players, TARGET_INTERVAL, true, None))));
}

/// `finalizeSpawn`, which leaves a mob's own out.
pub fn finalize_spawn(entity: &mut Entity) {
    let name = names::valkyrie_queen(&mut entity.random);
    boss::set_name(entity, name);
}

/// The bounds of her whole dungeon, if the mob is a queen.
pub fn set_bounds(entity: &mut Entity, [min, max]: [[f64; 3]; 2]) {
    if let Some(queen) = queen_mut(entity) {
        queen.bounds = Some(Aabb::new(min, max));
    }
}

pub fn save(queen: &Queen, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
    if let Some(bounds) = &queen.bounds {
        for (key, value) in BOUNDS.into_iter().zip(bounds.min.into_iter().chain(bounds.max)) {
            put(key, Tag::Double(value));
        }
    }
    put("Ready", Tag::Byte(i8::from(ready(data))));
}

/// Her own part after a boss's, whose room is her dungeon if she knows no other.
pub fn load(queen: &mut Queen, tag: &Compound, data: &mut SynchedData) {
    if queen.bounds.is_none() {
        queen.bounds = queen.boss.room.as_ref().map(|room| room.bounds);
    }
    if tag.get(BOUNDS[0]).is_some() {
        let [min_x, min_y, min_z, max_x, max_y, max_z] = BOUNDS.map(|key| tag.get(key).and_then(Tag::double_value).unwrap_or(0.0));
        queen.bounds = Some(Aabb::new([min_x, min_y, min_z], [max_x, max_y, max_z]));
    }
    if tag.get("Ready").is_some() {
        data.set(READY, EntityValue::Bool(tag.boolean("Ready").unwrap_or(false)));
    }
}

pub fn tick_start(entity: &mut Entity) {
    let shaken = entity.sync_velocity;
    if let Some(queen) = queen_mut(entity) {
        queen.shaken = shaken;
    }
}

pub fn tick_end(entity: &mut Entity, place: &Place, targeting: bool, effects: &mut Vec<Effect>) {
    if targeting && place.world.rules.boolean(MOB_GRIEFING) {
        break_blocks(entity, place, effects);
    }
    boss::evaporate_about(entity, place, Some(UNBREAKABLE), effects);
    valkyrie::fall_softly(entity, FALL_LIFT);
}

/// `breakBlocks`: what stands before her and where she is, at the height of her head or else her feet.
fn break_blocks(entity: &mut Entity, place: &Place, effects: &mut Vec<Effect>) {
    let [x, y, z] = entity.body.position;
    let head = [x, y + f64::from(entity.size().eye_height), z].map(|axis| axis.floor() as i32);
    let feet = [x, y, z].map(|axis| axis.floor() as i32);
    let facing = BY_YAW[((f64::from(entity.body.rotation[0]) / 90.0 + 0.5).floor() as i32 & 3) as usize];
    let level = &place.world.levels[place.level];
    for step in [facing.offset(), [0; 3]] {
        let spot = |from: [i32; 3]| -> [i32; 3] { std::array::from_fn(|axis| from[axis] + step[axis]) };
        let room = boss::boss(entity).and_then(|boss| boss.room.as_ref());
        let Some(broken) = [spot(head), spot(feet)].into_iter().find(|pos| boss::breaks(level, *pos, UNBREAKABLE, room)) else {
            continue;
        };
        effects.push(Effect::DestroyBlock(broken));
        let id = entity.id;
        effects.extend(hostility::swing(&mut mob_mut(&mut entity.behavior).living, id, MAIN_HAND, SwingAnimation::DEFAULT));
    }
}

/// Where `teleportAroundTarget` takes her, a way off from her target but never out of her room.
pub fn around(boss: &Boss, target: [f64; 3], [x, z]: [f32; 2]) -> [f64; 3] {
    let to = [target[0] + f64::from(x) * TELEPORT_DISTANCE, target[1], target[2] + f64::from(z) * TELEPORT_DISTANCE];
    match &boss.room {
        Some(room) => std::array::from_fn(|axis| to[axis].max(room.bounds.min[axis] + 1.0).min(room.bounds.max[axis] - 1.0)),
        None => to,
    }
}

/// `mobInteract`: she only speaks while she doesn't fight.
pub fn interact(entity: &Entity, player: &Interactor) -> Interacted {
    let idle = boss::boss(entity).is_some_and(|boss| !boss.fighting());
    if !player.main_hand || !idle {
        return Interacted::pass();
    }
    Interacted { swing: Some(Swing::Predicted), held: Held::Kept, effects: vec![Effect::Aether(Box::new(AetherEffect::QueenMet(player.uuid)))] }
}

/// What she says, as those who hear it read it.
fn line(entity: &Entity, key: &str) -> Tag {
    let name = boss::name(entity).map_or_else(|| Text::literal("").into_tag(), yellow);
    Text::literal("[").append(name).append(Text::literal("]: ").into_tag()).append(Text::translatable(&format!("{DIALOG}.{key}"), Vec::new()).into_tag()).into_tag()
}

fn yellow(name: Tag) -> Tag {
    match name {
        Tag::Compound(mut name) => {
            name.insert("color".to_owned(), Tag::String("yellow".to_owned()));
            Tag::Compound(name)
        }
        Tag::String(name) => Text::literal(&name).color("yellow").into_tag(),
        other => other,
    }
}

/// `chatWithNearby`.
fn announces(entity: &Entity, key: &str) -> Effect {
    boss::announces(vec![line(entity, key)], Some(Voice(INTERACT)))
}

/// `hurtServer` before a mob's: she suffers nothing but what she agreed to, from someone in her room.
pub fn before_hurt(entity: &Entity, source: &DamageSource, place: &Place, effects: &mut Vec<Effect>) -> bool {
    if source.is(BYPASSES_INVULNERABILITY) {
        return true;
    }
    let Some(attacker) = source.causing.as_ref().filter(|causing| causing.living()) else {
        return false;
    };
    if !ready(&entity.data) || place.world.difficulty == 0 {
        return false;
    }
    let near = boss::boss(entity).is_some_and(|boss| boss.reaches(attacker.position));
    if !near && attacker.player {
        effects.push(boss::too_far(attacker.uuid));
    }
    near
}

/// `hurtServer` after a valkyrie's. Whether it counts as hurt.
pub fn after_hurt(entity: &mut Entity, source: &DamageSource, hurt: bool, effects: &mut Vec<Effect>) -> bool {
    if source.is(BYPASSES_INVULNERABILITY) {
        return hurt;
    }
    if !hurt || health(&entity.data) <= 0.0 {
        return false;
    }
    if boss::boss(entity).is_some_and(|boss| !boss.fighting()) {
        effects.push(announces(entity, "fight"));
        boss::start(entity, effects);
    }
    true
}

/// `doHurtTarget` after a mob's.
pub fn struck(target: i32) -> Effect {
    Effect::Aether(Box::new(AetherEffect::QueenStruck(target)))
}

/// What she says and does as she dies, before her dungeon opens.
pub fn last_words(entity: &Entity) -> Vec<Effect> {
    vec![announces(entity, "defeated"), valkyrie::explosion(entity.id)]
}

impl<'a> MobCtx<'a> {
    fn queen(&mut self) -> &mut Queen {
        match self.aether.as_deref_mut() {
            Some(Aether::Queen(queen)) => queen,
            _ => unreachable!("only the queen has a queen's goals"),
        }
    }

    fn queen_target(&self) -> Option<calcite_ai::Glimpse> {
        self.target().and_then(|id| self.glimpse(id))
    }
}

/// `NpcDialogueGoal`: she stands and looks at whoever talks to her.
struct Talk;

impl Talk {
    fn listener(mob: &mut MobCtx<'_>) -> Option<calcite_ai::Glimpse> {
        let player = mob.queen().conversing?;
        mob.players.iter().find(|seen| seen.uuid == player).map(|seen| seen.glimpse).filter(|seen| seen.alive)
    }
}

impl<'a> Goal<MobCtx<'a>> for Talk {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Jump, Flag::Look, Flag::Move])
    }

    fn trace_name(&self) -> &'static str {
        "NpcDialogueGoal"
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        Talk::listener(mob).is_some_and(|player| !mob.queen().shaken && mob.distance_to_sqr(player.position) <= TALKS_WITHIN_SQR)
    }

    fn start(&mut self, mob: &mut MobCtx<'a>) {
        mob.random.next_int_bounded(LOOK_TICKS);
        mob.stop_navigation();
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>) {
        if let Some(player) = Talk::listener(mob) {
            let (body, controls) = mob.parts();
            controls.look.set_look_at(body, [player.position[0], player.eye_y, player.position[2]]);
        }
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>) {
        mob.queen().conversing = None;
    }
}

/// `GetUnstuckGoal`: she goes to a target that has long stood above her.
struct GetUnstuck {
    stuck: i32,
}

impl<'a> Goal<MobCtx<'a>> for GetUnstuck {
    fn flags(&self) -> Flags {
        Flags::NONE
    }

    fn trace_name(&self) -> &'static str {
        "GetUnstuckGoal"
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        let Some(target) = mob.queen_target() else {
            return false;
        };
        if target.position[1] <= mob.me.body.position[1] {
            self.stuck = 0;
            return false;
        }
        self.stuck += 1;
        let long = self.stuck > STUCK_TICKS;
        if long {
            self.stuck = 0;
        }
        long
    }

    fn start(&mut self, mob: &mut MobCtx<'a>) {
        if let Some(target) = mob.queen_target() {
            valkyrie::teleport(mob, target.position);
        }
    }
}

/// `ThunderCrystalAttackGoal`.
struct CallThunder {
    time: i32,
}

impl<'a> Goal<MobCtx<'a>> for CallThunder {
    fn flags(&self) -> Flags {
        Flags::NONE
    }

    fn trace_name(&self) -> &'static str {
        "ThunderCrystalAttackGoal"
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        mob.queen_target().is_some_and(|target| target.alive) && mob.me.world.difficulty != 0
    }

    fn requires_update_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>) {
        let Some(target) = mob.queen_target() else {
            return;
        };
        if mob.distance_to_sqr(target.position).sqrt() as f32 >= THUNDER_REACH {
            return;
        }
        self.time += 1;
        if self.time >= THUNDER_TICKS {
            mob.effects.push(Effect::Aether(Box::new(AetherEffect::ShootsCrystal(Throwable::ThunderCrystal, Some(target.id)))));
            self.time = mob.random.next_int_bounded(THUNDER_REST);
        }
    }
}

/// Whoever is near, once she fights.
struct Hunt(NearestAttackableTargetGoal);

impl<'a> Goal<MobCtx<'a>> for Hunt {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Target])
    }

    fn trace_name(&self) -> &'static str {
        "NearestAttackableTargetGoal"
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        mob.queen().boss.fighting() && self.0.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        self.0.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &mut MobCtx<'a>) {
        self.0.start(mob);
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>) {
        self.0.stop(mob);
    }
}

impl Game {
    /// `ValkyrieQueen.chat`.
    fn queen_tells(&mut self, level: usize, id: i32, player: ConnectionId, key: &str) {
        let Some(entity) = self.entities[level].get(id) else {
            return;
        };
        let message = line(entity, key);
        self.tell_player(player, &message);
        self.boss_voices(level, id, Voice(INTERACT));
    }

    /// A player's hand on her: she opens a talk, or tells them all to begin.
    pub(in crate::game) fn queen_met(&mut self, level: usize, id: i32, player: u128) {
        let Some((connection, seen)) = self.player_by_uuid(player).and_then(|connection| Some((connection, self.player_glimpse(self.player(connection)?).glimpse))) else {
            return;
        };
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        if ready(&entity.data) {
            let message = line(entity, "ready");
            self.boss_announces(level, id, &[message], Some(Voice(INTERACT)));
            return;
        }
        valkyrie::face(entity, &seen);
        let Some(queen) = queen_mut(entity).filter(|queen| queen.conversing.is_none()) else {
            return;
        };
        queen.conversing = Some(player);
        self.boss_voices(level, id, Voice(INTERACT));
        self.send_aether(connection, payload(DIALOGUE, &id.to_be_bytes()));
    }

    /// `doHurtTarget`'s last word to a player she killed.
    pub(in crate::game) fn queen_struck(&mut self, level: usize, id: i32, target: i32) {
        let Some(connection) = self.entities[level].player_connection(target) else {
            return;
        };
        if self.player(connection).is_some_and(|player| player.health() <= 0.0) {
            self.queen_tells(level, id, connection, "playerdeath");
        }
    }

    /// `NpcPlayerInteractPacket`: what a player answered her.
    pub(in crate::game) fn queen_answered(&mut self, connection: ConnectionId, data: &[u8]) {
        let mut reader = Reader::new(data);
        let (Ok(id), Ok(answer)) = (reader.i32(), reader.u8()) else {
            return;
        };
        let Some(level) = self.player(connection).map(|player| player.level_index()) else {
            return;
        };
        if !self.entities[level].get(id).is_some_and(is_queen) {
            return;
        }
        match answer {
            0 => self.queen_tells(level, id, connection, "answer"),
            1 if self.shared.world.difficulty == 0 => self.queen_tells(level, id, connection, "peaceful"),
            1 if self.takes_medals(connection) => {
                let message = self.entities[level].get(id).map(|entity| line(entity, "begin"));
                self.boss_announces(level, id, message.as_slice(), Some(Voice(INTERACT)));
                if let Some(entity) = self.entities[level].get_mut(id) {
                    entity.data.set(READY, EntityValue::Bool(true));
                }
            }
            1 => self.queen_tells(level, id, connection, "no_medals"),
            2 => self.queen_tells(level, id, connection, "deny_fight"),
            _ => self.queen_tells(level, id, connection, "goodbye"),
        }
        if let Some(queen) = self.entities[level].get_mut(id).and_then(queen_mut) {
            queen.conversing = None;
        }
    }

    /// Whether the player had the medals, which are gone then.
    fn takes_medals(&mut self, connection: ConnectionId) -> bool {
        let medal = calcite_data::entry_id("minecraft:item", MEDAL);
        self.player_suffers(connection, |player, arena| player.pays(|stack| Some(stack.item) == medal, MEDALS, arena.commands, arena.shared)).unwrap_or(false)
    }
}
