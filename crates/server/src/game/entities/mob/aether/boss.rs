//! `AetherBossMob` and Nitrogen's `BossMob`: what the Slider, the Valkyrie Queen and the Sun Spirit share. Each has a
//! bar that shows while it fights, a name of its own, and, in a dungeon, a room it fights in.

use std::sync::{Arc, Mutex, MutexGuard};

use calcite_java::gson::{self, Style};
use calcite_java::double_to_string;
use calcite_nbt::{Compound, Tag};
use calcite_physics::{CollisionContext, block_collision_shape, outline_shape};
use calcite_protocol::{write_utf, write_varint};
use calcite_protocol::play::{EntityValue, SimpleParticles};
use calcite_random::RandomSource;

use super::super::death::MobKill;
use super::super::health;
use super::super::hurt::Place;
use super::super::view::MobCtx;
use super::{Aether, AetherEffect, aether, aether_mut};
use crate::game::Game;
use crate::game::entities::data::{CUSTOM_NAME, SynchedData};
use crate::game::entities::entity::{Entity, insecure_uuid};
use crate::game::entities::tick::Effect;
use crate::game::commands::component_json;
use crate::game::play::DamageSource;
use crate::game::play::body::Footstep;
use crate::game::sounds::{BLOCKS, sound_id};
use crate::game::text::Text;
use crate::messages::ConnectionId;
use crate::modded::aether::player::payload;
use crate::physics::Aabb;
use crate::world::Level;
use crate::world::interaction::value;
use crate::world::boss_event::{BossEvent, Outbox, PLAY_BOSS_MUSIC, ServerBossEvent};

const RED: i32 = 2;
const PROGRESS: i32 = 0;
const SPAWN_CHANNEL: &str = "neoforge:advanced_add_entity";
const SHOW_CHANNEL: &str = "aether:add_custom_bossbar";
const HIDE_CHANNEL: &str = "aether:remove_custom_bossbar";
const MAX_JSON: usize = 32767;
const DOORWAY: &str = "aether:boss_doorway_";
const UPDATE_ROOM: u32 = 3;
const INVISIBLE: &str = "invisible";
const FACING: &str = "facing";
const WATERLOGGED: &str = "waterlogged";
const POOF: &str = "minecraft:poof";
const EVAPORATE: &str = "aether:block.water.evaporate";
const EVAPORATE_VOLUME: f32 = 0.5;
const EVAPORATE_PITCH: f32 = 2.6;
const EVAPORATE_SPREAD: f32 = 0.8;
const TRAPDOOR: &str = "aether:skyroot_trapdoor";
const TOO_FAR: &str = "gui.nitrogen_internals.boss.message.far";
/// What killing any of them is worth.
pub const EXPERIENCE: i32 = 50;
/// How far `getDefaultBounds` reaches past the boss.
const EVAPORATES_WITHIN: f64 = 1.0;
const NEARBY: f64 = 16.0;
const SIGHT_RANGE: f64 = 128.0;

/// A boss's bar, which its trackers hold on to as well: they leave it when they lose sight of the boss.
#[derive(Clone)]
pub struct Bar(Arc<Mutex<ServerBossEvent<ConnectionId>>>);

impl Bar {
    fn new(uuid: u128, name: Tag) -> Bar {
        let mut event = ServerBossEvent::new(BossEvent::new(uuid, name, RED, PROGRESS, PLAY_BOSS_MUSIC));
        event.set_visible(false, &mut Outbox::new());
        Bar(Arc::new(Mutex::new(event)))
    }

    fn event(&self) -> MutexGuard<'_, ServerBossEvent<ConnectionId>> {
        self.0.lock().expect("nothing panics while it holds a boss's bar")
    }

    fn named(&self, channel: &str, boss: i32) -> Vec<u8> {
        payload(channel, &[&self.event().event().uuid().to_be_bytes()[..], &boss.to_be_bytes()].concat())
    }

    /// `stopSeenByPlayer`.
    pub fn unseen(&self, boss: i32, viewer: ConnectionId) -> Vec<Vec<u8>> {
        let mut out = Outbox::new();
        self.event().remove_player(viewer, &mut out);
        std::iter::once(self.named(HIDE_CHANNEL, boss)).chain(out.into_iter().map(|(_, packet)| packet)).collect()
    }

    /// Whoever leaves the game hears no more of it.
    pub fn forget(&self, viewer: ConnectionId) {
        self.event().forget_player(viewer);
    }
}

/// Nitrogen's `BossRoomTracker`.
#[derive(Clone)]
pub struct Room {
    pub origin: [f64; 3],
    pub bounds: Aabb,
    pub players: Vec<u128>,
}

impl Room {
    fn read(tag: &Compound) -> Option<Room> {
        let point = |key: &str| {
            let Some(Tag::List(axes)) = tag.get(key) else {
                return None;
            };
            let axes: Vec<f64> = axes.iter().filter_map(Tag::double_value).collect();
            <[f64; 3]>::try_from(axes).ok()
        };
        let Some(Tag::List(players)) = tag.get("dungeon_players") else {
            return None;
        };
        let players = players.iter().filter_map(read_uuid).collect();
        Some(Room { origin: point("origin_coordinates")?, bounds: Aabb::new(point("min_bounds")?, point("max_bounds")?), players })
    }

    fn tag(&self) -> Tag {
        let point = |axes: [f64; 3]| Tag::List(axes.map(Tag::Double).to_vec());
        let mut tag = Compound::new();
        tag.insert("origin_coordinates".to_owned(), point(self.origin));
        tag.insert("min_bounds".to_owned(), point(self.bounds.min));
        tag.insert("max_bounds".to_owned(), point(self.bounds.max));
        tag.insert("dungeon_players".to_owned(), Tag::List(self.players.iter().map(|player| Tag::IntArray(ints(*player).to_vec())).collect()));
        Tag::Compound(tag)
    }

    fn json(&self) -> String {
        let point = |axes: [f64; 3]| axes.map(double_to_string).join(",");
        let players: Vec<String> = self.players.iter().map(|player| format!("[{}]", ints(*player).map(|part| part.to_string()).join(","))).collect();
        format!(
            r#"{{"origin_coordinates":[{}],"min_bounds":[{}],"max_bounds":[{}],"dungeon_players":[{}]}}"#,
            point(self.origin),
            point(self.bounds.min),
            point(self.bounds.max),
            players.join(",")
        )
    }

    pub fn holds(&self, position: [f64; 3]) -> bool {
        self.bounds.contains(position)
    }

    /// `isPlayerWithinRoomInterior`: not in the room's walls, floor or ceiling.
    pub fn holds_within(&self, position: [f64; 3]) -> bool {
        self.bounds.deflate(1.0).contains(position)
    }

    pub fn holds_block(&self, block: [i32; 3]) -> bool {
        self.holds(block.map(|axis| f64::from(axis) + 0.5))
    }
}

fn ints(uuid: u128) -> [i32; 4] {
    [96, 64, 32, 0].map(|shift| (uuid >> shift) as u32 as i32)
}

fn read_uuid(tag: &Tag) -> Option<u128> {
    let Tag::IntArray(parts) = tag else {
        return None;
    };
    (parts.len() == 4).then(|| parts.iter().fold(0, |uuid, part| uuid << 32 | u128::from(*part as u32)))
}

pub struct Boss {
    bar: Bar,
    pub room: Option<Room>,
    /// What its bar's viewers are to hear with its next tick, of what a command changed.
    unsent: Outbox,
}

impl Boss {
    pub fn new(name: &str) -> Boss {
        Boss { bar: Bar::new(0, Tag::String(name.to_owned())), room: None, unsent: Outbox::new() }
    }

    pub fn fighting(&self) -> bool {
        self.bar.event().visible()
    }

    /// Whether the boss answers to someone there: anyone, if it has no room.
    pub fn reaches(&self, position: [f64; 3]) -> bool {
        self.room.as_ref().is_none_or(|room| room.holds_within(position))
    }

    fn set_fighting(&self, fighting: bool, effects: &mut Vec<Effect>) {
        let mut out = Outbox::new();
        self.bar.event().set_visible(fighting, &mut out);
        effects.extend(delivered(out));
    }

    fn set_progress(&self, progress: f32, effects: &mut Vec<Effect>) {
        let mut out = Outbox::new();
        self.bar.event().set_progress(progress, &mut out);
        effects.extend(delivered(out));
    }

    /// `trackPlayers`: whoever comes in fights along, and whoever dies or leaves doesn't. Those who left.
    fn track_players(&mut self, mob: &Seen<'_>, effects: &mut Vec<Effect>) -> Vec<calcite_ai::PlayerGlimpse> {
        let Some(room) = &mut self.room else {
            return Vec::new();
        };
        let mut out = Outbox::new();
        let mut bar = self.bar.event();
        for player in mob.players.iter().filter(|player| player.glimpse.alive) {
            if room.players.contains(&player.uuid) || !Aabb::of_body(player.glimpse.position, player.glimpse.size[0], player.glimpse.size[1]).intersects(&room.bounds) {
                continue;
            }
            if let Some(connection) = mob.store.player_connection(player.glimpse.id) {
                bar.add_player(connection, &mut out);
            }
            room.players.push(player.uuid);
        }
        let mut left = Vec::new();
        let bounds = room.bounds;
        room.players.retain(|uuid| {
            let Some(player) = mob.players.iter().find(|player| player.uuid == *uuid) else {
                return true;
            };
            if bounds.contains(player.glimpse.position) && player.glimpse.alive {
                return true;
            }
            if let Some(connection) = mob.store.player_connection(player.glimpse.id) {
                bar.remove_player(connection, &mut out);
            }
            left.push(*player);
            false
        });
        drop(bar);
        effects.extend(delivered(out));
        left
    }
}

struct Seen<'a> {
    players: &'a [calcite_ai::PlayerGlimpse],
    store: &'a crate::game::entities::Entities,
}

fn delivered(out: Outbox) -> impl Iterator<Item = Effect> {
    out.into_iter().map(|(viewer, packet)| Effect::ToPlayer(viewer, packet))
}

/// What becomes of a boss's room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomChange {
    Close,
    Open,
    /// The boss is dead: nothing in its dungeon stays locked.
    TearDown,
}

pub struct Triumph {
    pub players: Vec<u128>,
    pub kill: MobKill,
}

fn effect(effect: AetherEffect) -> Effect {
    Effect::Aether(Box::new(effect))
}

pub fn boss(entity: &Entity) -> Option<&Boss> {
    aether(entity)?.boss()
}

fn boss_mut(entity: &mut Entity) -> Option<&mut Boss> {
    aether_mut(entity)?.boss_mut()
}

/// The constructor's part.
pub fn constructed(entity: &mut Entity) {
    let Some(name) = name(entity) else {
        return;
    };
    let uuid = insecure_uuid(&mut entity.random);
    if let Some(boss) = boss_mut(entity) {
        boss.bar = Bar::new(uuid, name);
    }
    if let Some(mob) = super::super::state_mut(entity) {
        mob.persistence_required = true;
    }
}

pub fn name(entity: &Entity) -> Option<Tag> {
    match entity.data.get(aether(entity)?.boss_name_slot()?) {
        EntityValue::Component(_, name) => Some(name.clone()),
        _ => None,
    }
}

fn put_name((data, boss): (&mut SynchedData, &mut Boss), slot: u8, name: Tag) {
    if let EntityValue::Component(serializer, _) = data.get(slot) {
        let serializer = *serializer;
        data.set(slot, EntityValue::Component(serializer, name.clone()));
    }
    boss.bar.event().set_name(name, &mut boss.unsent);
}

/// `setBossName`.
pub fn set_name(entity: &mut Entity, name: Tag) {
    let Some(slot) = aether(entity).and_then(Aether::boss_name_slot) else {
        return;
    };
    let Entity { data, behavior, .. } = entity;
    if let super::super::MobKind::Aether(aether) = &mut super::super::mob_mut(behavior).kind
        && let Some(boss) = aether.boss_mut()
    {
        put_name((data, boss), slot, name);
    }
}

/// `setCustomName`'s own part: a boss goes by the name it is given.
pub fn named(entity: &mut Entity) {
    if boss(entity).is_none() {
        return;
    }
    if let EntityValue::Name(Some(name)) = entity.data.get(CUSTOM_NAME) {
        let name = name.clone();
        set_name(entity, name);
    }
}

pub fn save(aether: &Aether, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
    let (Some(boss), Some(slot)) = (aether.boss(), aether.boss_name_slot()) else {
        return;
    };
    if let EntityValue::Component(_, name) = data.get(slot) {
        put("BossName", name.clone());
    }
    put("BossFight", Tag::Byte(i8::from(boss.fighting())));
    if let Some(room) = &boss.room {
        put("Dungeon", room.tag());
    }
}

pub fn load(aether: &mut Aether, tag: &Compound, data: &mut SynchedData) {
    let Some(slot) = aether.boss_name_slot() else {
        return;
    };
    let Some(boss) = aether.boss_mut() else {
        return;
    };
    if tag.get("CustomName").is_some()
        && let EntityValue::Name(Some(name)) = data.get(CUSTOM_NAME)
    {
        let name = name.clone();
        put_name((data, boss), slot, name);
    }
    if let Some(name) = tag.get("BossName") {
        let decoded = crate::game::component::decode(&crate::game::component::Decoding::new(), name).into_result();
        if let Ok(name) = decoded {
            put_name((data, boss), slot, crate::game::component::encode(&name));
        }
    }
    boss.bar.event().set_visible(tag.boolean("BossFight").unwrap_or(false), &mut boss.unsent);
    if let Some(Tag::Compound(room)) = tag.get("Dungeon")
        && let Some(room) = Room::read(room)
    {
        boss.room = Some(room);
    }
}

/// `writeBossSpawnData`: what a client hears of a boss that it doesn't of other mobs, with the packet that adds it.
pub fn spawn_data(entity: &Entity) -> Option<Vec<u8>> {
    let boss = boss(entity)?;
    let mut data = Vec::new();
    let name = name(entity).map(|name| gson::to_string(&component_json(&name), Style { pretty: false, html_safe: true }));
    optional(&mut data, name)?;
    data.push(u8::from(boss.fighting()));
    optional(&mut data, boss.room.as_ref().map(Room::json))?;
    let mut packet = Vec::new();
    write_varint(&mut packet, entity.id);
    write_varint(&mut packet, data.len() as i32);
    packet.extend(data);
    Some(payload(SPAWN_CHANNEL, &packet))
}

fn optional(out: &mut Vec<u8>, json: Option<String>) -> Option<()> {
    out.push(u8::from(json.is_some()));
    match json {
        Some(json) => write_utf(out, &json, MAX_JSON).ok(),
        None => Some(()),
    }
}

pub fn bar(entity: &Entity) -> Option<Bar> {
    boss(entity).map(|boss| boss.bar.clone())
}

/// `startSeenByPlayer`.
pub fn seen(entity: &Entity, viewer: ConnectionId, player: u128) -> Vec<Vec<u8>> {
    let Some(boss) = boss(entity) else {
        return Vec::new();
    };
    let mut out = Outbox::new();
    if boss.room.as_ref().is_none_or(|room| room.players.contains(&player)) {
        boss.bar.event().add_player(viewer, &mut out);
    }
    std::iter::once(boss.bar.named(SHOW_CHANNEL, entity.id)).chain(out.into_iter().map(|(_, packet)| packet)).collect()
}

/// What its bar's viewers were still to hear.
pub fn tick_start(entity: &mut Entity, effects: &mut Vec<Effect>) {
    if let Some(boss) = boss_mut(entity) {
        effects.extend(delivered(std::mem::take(&mut boss.unsent)));
    }
}

/// `customServerAiStep`: its bar, and who is in its room.
pub fn custom_server_ai_step(mob: &mut MobCtx<'_>) {
    let progress = health(mob.data) / mob.me.living.max_health();
    let position = mob.me.body.position;
    let seen = Seen { players: mob.players, store: mob.store };
    let mut effects = Vec::new();
    let Some(boss) = mob.aether.as_deref_mut().and_then(Aether::boss_mut) else {
        return;
    };
    boss.set_progress(progress, &mut effects);
    let left = boss.track_players(&seen, &mut effects);
    let resets = boss.fighting() && boss.room.as_ref().is_some_and(|room| room.players.is_empty() || !room.holds(position));
    if let Some(Aether::SunSpirit(_)) = mob.aether.as_deref() {
        super::sun_spirit::left(&left, &mut effects);
    }
    mob.effects.extend(effects);
    if resets {
        reset(mob);
    }
}

/// `reset`: the fight is over, and nobody won it.
fn reset(mob: &mut MobCtx<'_>) {
    super::slider::reset(mob);
    let mut effects = Vec::new();
    if let Some(boss) = mob.aether.as_deref_mut().and_then(Aether::boss_mut) {
        boss.set_fighting(false, &mut effects);
        effects.extend(boss.room.is_some().then(|| effect(AetherEffect::RoomChanges(RoomChange::Open))));
    }
    mob.effects.extend(effects);
    calcite_ai::CombatView::set_target(mob, None);
}

/// The fight begins with a boss in full health, behind closed doors.
pub fn start(entity: &mut Entity, effects: &mut Vec<Effect>) {
    let Entity { data, behavior, .. } = entity;
    let mob = super::super::mob_mut(behavior);
    let max = mob.living.max_health();
    super::super::set_health(data, &mob.living, max);
    if let Some(boss) = boss_mut(entity) {
        boss.set_fighting(true, effects);
        effects.extend(boss.room.is_some().then(|| effect(AetherEffect::RoomChanges(RoomChange::Close))));
    }
}

/// `die`'s own part before a mob's: all who fought it have killed it, once it has had its last words.
pub fn died(entity: &Entity, source: &DamageSource, place: &Place, last_words: Vec<Effect>, effects: &mut Vec<Effect>) {
    let Some(boss) = boss(entity) else {
        return;
    };
    let max = super::super::state(entity).map_or(1.0, |mob| mob.living.max_health());
    boss.set_progress(health(&entity.data) / max, effects);
    effects.extend(last_words);
    let Some(room) = &boss.room else {
        return;
    };
    let mut facts = super::super::loot_facts(entity, &place.world.levels[place.level]);
    facts.dimension = Some(place.world.levels[place.level].name.clone());
    let kill = MobKill { credited: None, facts, blow: source.blow(), killed_by: None, victim: entity.uuid, kind: entity.kind };
    effects.push(effect(AetherEffect::DungeonWon(Box::new(Triumph { players: room.players.clone(), kill }))));
    effects.push(effect(AetherEffect::RoomChanges(RoomChange::TearDown)));
}

/// `displayTooFarMessage`.
pub fn too_far(player: u128) -> Effect {
    tells(player, Text::translatable(TOO_FAR, Vec::new()).into_tag())
}

pub fn tells(player: u128, message: Tag) -> Effect {
    effect(AetherEffect::Tells(player, message))
}

/// The sound a boss makes as it speaks.
#[derive(Clone, Copy)]
pub struct Voice(pub &'static str);

/// `chatWithNearby`: what everyone in its room who can be seen from there hears of it.
pub fn announces(messages: Vec<Tag>, voice: Option<Voice>) -> Effect {
    effect(AetherEffect::Announces(messages, voice))
}

/// `evaporate`: the liquids about a boss, as far as that reaches past it each way.
pub fn evaporate(entity: &Entity, place: &Place, (below, above): ([f64; 3], [f64; 3]), spares: Option<&str>, effects: &mut Vec<Effect>) {
    if !place.world.rules.boolean(calcite_data::game_rule_ids::MOB_GRIEFING) {
        return;
    }
    let area = entity.bounding_box();
    let min: [i32; 3] = std::array::from_fn(|axis| (area.min[axis] - below[axis]).floor() as i32);
    let max: [i32; 3] = std::array::from_fn(|axis| ((area.max[axis] - 1.0).ceil() + above[axis]).floor() as i32);
    let level = &place.world.levels[place.level];
    let spared = |state: calcite_data::BlockState| spares.is_some_and(|tag| state.is_in_tag(tag));
    let mut dried = Vec::new();
    for z in min[2]..=max[2] {
        for y in min[1]..=max[1] {
            for x in min[0]..=max[0] {
                let state = level.block([x, y, z]);
                if !state.has_fluid() {
                    continue;
                }
                let dries = match state.is_liquid_block() {
                    true => !spared(state),
                    false => value(state, WATERLOGGED).is_some() && !spared(state.fluid_state().legacy_block()),
                };
                if dries {
                    dried.push([x, y, z]);
                }
            }
        }
    }
    if !dried.is_empty() {
        effects.push(effect(AetherEffect::Evaporates(dried)));
    }
}

/// `evaporate` within `getDefaultBounds`.
pub fn evaporate_about(entity: &Entity, place: &Place, spares: Option<&str>, effects: &mut Vec<Effect>) {
    evaporate(entity, place, ([EVAPORATES_WITHIN; 3], [EVAPORATES_WITHIN; 3]), spares, effects);
}

/// `isBreakable` of a boss that this tag's blocks withstand.
pub fn breakable(state: calcite_data::BlockState, withstands: &str) -> bool {
    !state.is_air() && !state.is_in_tag(withstands) && (0.0..100.0).contains(&state.block().destroy_time())
}

/// Whether a boss breaks the block there: one that stands in its way, in its room.
pub fn breaks(level: &Level, pos: [i32; 3], withstands: &str, room: Option<&Room>) -> bool {
    let state = level.block(pos);
    breakable(state, withstands)
        && (outline_shape(state, level, pos, &CollisionContext::empty()).is_block() || !block_collision_shape(state, level, pos).is_empty())
        && room.is_none_or(|room| room.holds_block(pos))
}

/// The blocks of a box, as `BlockPos.betweenClosed` goes through them.
pub fn blocks_in([min, max]: [[i32; 3]; 2]) -> impl Iterator<Item = [i32; 3]> {
    (min[2]..=max[2]).flat_map(move |z| (min[1]..=max[1]).flat_map(move |y| (min[0]..=max[0]).map(move |x| [x, y, z])))
}

/// `convertBlock`: what a locked block of a dead boss's dungeon turns into.
fn unlocked(state: calcite_data::BlockState, boss: &Aether) -> Option<calcite_data::BlockState> {
    let name = state.block().name();
    let plain = |name: &str| calcite_data::Block::from_name(name).map(calcite_data::Block::default_state);
    let trapdoor = || {
        let trapdoor = plain(TRAPDOOR)?;
        trapdoor.with_named(FACING, value(state, FACING)?)
    };
    match (boss, name.strip_prefix("aether:")?) {
        (Aether::Slider(_), "locked_carved_stone") => plain("aether:carved_stone"),
        (Aether::Slider(_), "locked_sentry_stone") => plain("aether:sentry_stone"),
        (Aether::Slider(_), "boss_doorway_carved_stone") => plain("minecraft:air"),
        (Aether::Slider(_), "treasure_doorway_carved_stone") => trapdoor(),
        (Aether::Queen(_), "locked_angelic_stone" | "trapped_angelic_stone") => plain("aether:angelic_stone"),
        (Aether::Queen(_), "locked_light_angelic_stone" | "trapped_light_angelic_stone") => plain("aether:light_angelic_stone"),
        (Aether::Queen(_), "boss_doorway_angelic_stone") => plain("minecraft:air"),
        (Aether::Queen(_), "treasure_doorway_angelic_stone") => trapdoor(),
        (Aether::SunSpirit(_), "locked_hellfire_stone") => plain("aether:hellfire_stone"),
        (Aether::SunSpirit(_), "locked_light_hellfire_stone") => plain("aether:light_hellfire_stone"),
        (Aether::SunSpirit(_), "boss_doorway_hellfire_stone" | "treasure_doorway_hellfire_stone") => plain("minecraft:air"),
        _ => None,
    }
}

/// `hasLineOfSight`, outside the mob's turn.
fn in_sight(entity: &Entity, level: &Level, target: &calcite_ai::Glimpse) -> bool {
    let [x, y, z] = entity.body.position;
    let from = [x, y + f64::from(entity.size().eye_height), z];
    let to = [target.position[0], target.eye_y, target.position[2]];
    let distance = (0..3).map(|axis| (to[axis] - from[axis]) * (to[axis] - from[axis])).sum::<f64>().sqrt();
    distance <= SIGHT_RANGE && level.clip_colliders_for(from, to, &entity.collider().context(entity.body.fall_distance, y)).miss
}

impl Game {
    /// `grantAdvancements`: everyone in the room is credited with the kill.
    pub(in crate::game) fn dungeon_won(&mut self, level: usize, id: i32, mut triumph: Triumph) {
        self.complete_own_facts(level, id, &mut triumph.kill.facts);
        for player in std::mem::take(&mut triumph.players) {
            let here = self.player_by_uuid(player).and_then(|connection| self.player(connection)).is_some_and(|player| player.level_index() == level);
            if here {
                triumph.kill.credited = Some(player);
                self.credit_mob_kill(&triumph.kill);
            }
        }
    }

    /// `modifyRoom`.
    pub(in crate::game) fn change_room(&mut self, level: usize, id: i32, change: RoomChange) {
        let Some(entity) = self.entities[level].get(id) else {
            return;
        };
        let (Some(aether), Some(bounds)) = (aether(entity), boss(entity).and_then(|boss| boss.room.as_ref()).map(|room| room.bounds)) else {
            return;
        };
        let bounds = match aether {
            Aether::Queen(queen) if change == RoomChange::TearDown => queen.bounds.unwrap_or(bounds),
            _ => bounds,
        };
        let place = &self.shared.world.levels[level];
        let mut changed = Vec::new();
        for pos in blocks_in([bounds.min, bounds.max].map(|corner| corner.map(|axis| axis as i32))) {
            let state = place.block(pos);
            let becomes = match change {
                RoomChange::TearDown => unlocked(state, aether),
                _ if state.block().name().starts_with(DOORWAY) => state.with_named(INVISIBLE, if change == RoomChange::Open { "true" } else { "false" }),
                _ => None,
            };
            changed.extend(becomes.map(|becomes| (pos, becomes)));
        }
        for (pos, state) in changed {
            self.shared.world.levels[level].set_block(pos, state, UPDATE_ROOM);
        }
        self.send_level_events(level);
    }

    /// Tells the messages to the players in a boss's room whom it could see, or near it if it has none.
    pub(in crate::game) fn boss_announces(&mut self, level: usize, id: i32, messages: &[Tag], voice: Option<Voice>) {
        let Some(entity) = self.entities[level].get(id) else {
            return;
        };
        let area = boss(entity).and_then(|boss| boss.room.as_ref()).map_or_else(|| entity.bounding_box().inflate([NEARBY; 3]), |room| room.bounds);
        let place = &self.shared.world.levels[level];
        let hears = |player: &calcite_ai::PlayerGlimpse| player.seen_by_anyone && area.contains(player.glimpse.position) && in_sight(entity, place, &player.glimpse);
        let hearers: Vec<ConnectionId> = self.player_glimpses(level).iter().filter(|player| hears(player)).filter_map(|player| self.entities[level].player_connection(player.glimpse.id)).collect();
        for message in messages {
            for &hearer in &hearers {
                self.tell_player(hearer, message);
                if let Some(voice) = voice {
                    self.boss_voices(level, id, voice);
                }
            }
        }
    }

    pub(in crate::game) fn boss_voices(&mut self, level: usize, id: i32, Voice(sound): Voice) {
        let Some(entity) = self.entities[level].get_mut(id) else {
            return;
        };
        let pitch = super::voice_pitch(entity);
        let source = super::super::mob_mut(&mut entity.behavior).sound_source();
        if let Some(sound) = super::entity_sound(entity, sound, 1.0, pitch) {
            self.play_footstep(level, &sound, source, None);
        }
    }

    /// `evaporate`, with a puff and a hiss for each block.
    pub(in crate::game) fn boss_evaporates(&mut self, level: usize, blocks: &[[i32; 3]]) {
        for &pos in blocks {
            let puff = {
                let level = &mut self.shared.world.levels[level];
                let state = level.block(pos);
                let dried = if state.is_liquid_block() { calcite_data::Block::from_name("minecraft:air").map(calcite_data::Block::default_state) } else { state.with_named(WATERLOGGED, "false") };
                if let Some(dried) = dried {
                    level.set_block(pos, dried, UPDATE_ROOM);
                }
                level.removal_puff(pos)
            };
            self.send_nearby_particles(level, puff, &SimpleParticles { particle: calcite_data::particle_id(POOF), position: puff, spread: [0.0; 3], speed: [0.0; 3], count: 1 });
            let random = &mut self.shared.world.levels[level].random;
            let pitch = EVAPORATE_PITCH + (random.next_float() - random.next_float()) * EVAPORATE_SPREAD;
            let position = pos.map(|axis| f64::from(axis) + 0.5);
            self.play_footstep(level, &Footstep { sound: sound_id(EVAPORATE).into(), volume: EVAPORATE_VOLUME, pitch, position }, BLOCKS, None);
        }
        self.send_level_events(level);
    }
}
