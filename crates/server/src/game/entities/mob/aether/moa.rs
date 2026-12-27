//! `Moa`: the bird players hatch, raise and fly on. Its jumps off the air are its rider's client's to make; the server
//! tells it how many it has. Boarding one is in `game/moas.rs`.

use calcite_ai::{
    CombatView, Controlled, FloatGoal, Flag, Flags, Goal, LookAtPlayerGoal, MeleeAttackGoal, MobView, NearestAttackableTargetGoal, PanicGoal, Prey, RandomLookAroundGoal,
    RandomStrollGoal, Targeting, reduced_tick_delay,
};
use calcite_data::attribute_ids::MOVEMENT_SPEED;
use calcite_data::attribute_id;
use calcite_items::ItemStack;
use calcite_nbt::{Compound, Tag};
use calcite_pathfinding::{NavigationKind, PathType};
use calcite_protocol::play::EntityValue;
use calcite_random::{LegacyRandom, RandomSource, unique_seed};

use super::super::ageable::{Animal, in_item_tag};
use super::super::combat::uuid_of;
use super::super::interact::{Held, Interacted, Interactor, Swing, held_is};
use super::super::navigation::Navigation;
use super::super::view::MobCtx;
use super::super::voice::sound_id;
use super::super::{MobState, mob_mut, state};
use super::mount::{self, Mount};
use super::{Aether, AetherEffect};
use crate::game::entities::data::{SILENT, SynchedData};
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::entities::wire_values::{reference_of, reference_value};
use crate::game::play::body::Footstep;
use crate::game::sounds::NEUTRAL;
use crate::modded::aether::moa_types::{BLUE, MoaType, moa_type, random_type};
use crate::physics::Dimensions;
use crate::world::fluids::water;

pub const MOA: &str = "aether:moa";
const FOOD: &str = "aether:moa_food_items";
const NATURE_STAFF: &str = "aether:nature_staff";
const MAX_JUMPS: &str = "aether:moa_max_jumps";

const MOA_UUID: u8 = 22;
const MOA_TYPE: u8 = 23;
const RIDER: u8 = 24;
const LAST_RIDER: u8 = 25;
const REMAINING_JUMPS: u8 = 26;
const HUNGRY: u8 = 27;
const AMOUNT_FED: u8 = 28;
const PLAYER_GROWN: u8 = 29;
const SITTING: u8 = 30;
const FOLLOWING: u8 = 31;

/// A moa's age changes by meals alone, so only in steps of one.
pub const AGE_STEP: i32 = 8000;
const BABY_AGE: i32 = -24000;
const MEALS: i32 = 3;
const LOOK_DISTANCE: f32 = 6.0;
const PANIC_SPEED: f64 = 0.65;
const STROLL_SPEED: f64 = 0.35;
const FOLLOW_RANGE: f64 = 10.0;
const FOLLOW_NEAR: f64 = 6.25;
const FOLLOW_CALM: i32 = 100;
const EXTRA_HEAD_TURN: i32 = 20;
const EGG_TIME: i32 = 6000;
const EGG_SOUND: &str = "aether:entity.moa.egg";
const PITCH_SPREAD: f32 = 0.2;
const HEAL_CHANCE: i32 = 900;
const HUNGER_CHANCE: i32 = 2000;
const GRUMBLE_CHANCE: i32 = 10;
const FLAP_SOUND: &str = "aether:entity.moa.flap";
const LOOSE_FALL: f64 = -0.1;
const RIDDEN_FALL: f64 = -0.5;
const MEAL_HEALTH: f32 = 5.0;
const DEFAULT_JUMPS: i32 = 3;
const DEFAULT_SPEED: f32 = 0.155;
const RIDDEN_AIR_SHARE: f32 = 0.45;
const LOOSE_AIR_SHARE: f32 = 0.025;
const SEAT_DROP: f64 = -0.65;
const SITTING_SEAT_DROP: f64 = -0.575;
const WILD_SWETS: &str = "aether:wild_swets";
const AECHOR_PLANTS: &[&str] = &["aether:aechor_plant"];
const SWETS: &[&str] = &["aether:blue_swet", "aether:golden_swet"];

pub struct Moa {
    pub animal: Animal,
    pub mount: Mount,
    egg_time: i32,
    flap_cooldown: i32,
}

impl Default for Moa {
    /// Its first egg's time is drawn as it is made, before anything can seed its random.
    fn default() -> Moa {
        let mut animal = Animal::default();
        animal.ageable.age_step = Some(AGE_STEP);
        Moa { animal, mount: Mount::default(), egg_time: egg_time(&mut LegacyRandom::new(unique_seed())), flap_cooldown: 0 }
    }
}

fn egg_time(random: &mut impl RandomSource) -> i32 {
    random.next_int_bounded(EGG_TIME) + EGG_TIME
}

pub fn constructed(mob: &mut MobState) {
    mob.navigation = Navigation::of(NavigationKind::Fall, &mob.living);
    mob.navigation.path.set_can_float(true);
    for path in [PathType::FireInNeighbor, PathType::Fire, PathType::PowderSnow, PathType::DamagingInNeighbor, PathType::Damaging, PathType::Lava] {
        mob.navigation.malus.set(path, -1.0);
    }
    let goals = &mut mob.selectors.goals;
    goals.add_goal(0, Box::new(FloatGoal::new()));
    goals.add_goal(1, Box::new(PanicGoal::new(PANIC_SPEED)));
    goals.add_goal(2, Box::new(MoaFollow::default()));
    goals.add_goal(3, Box::new(ContinuousMelee { melee: MeleeAttackGoal::new(1.0, true), speed: 1.0 }));
    goals.add_goal(4, Box::new(RandomStrollGoal::falling(STROLL_SPEED)));
    goals.add_goal(5, Box::new(LookAtPlayerGoal::new(LOOK_DISTANCE)));
    goals.add_goal(6, Box::new(RandomLookAroundGoal::default()));
    let targets = &mut mob.selectors.targets;
    targets.add_goal(1, Box::new(Guards(NearestAttackableTargetGoal::new(Prey::Mod(WILD_SWETS), false))));
    targets.add_goal(2, Box::new(Guards(NearestAttackableTargetGoal::new(Prey::Kinds(AECHOR_PLANTS), false))));
}

/// `Prey::Mod`'s candidates for the moa: swets that aren't friendly.
pub fn prey(store: &crate::game::entities::Entities, prey: &str, area: &crate::physics::Aabb) -> Vec<i32> {
    if prey != WILD_SWETS {
        return Vec::new();
    }
    let swets = store.search_kinds(area, crate::game::entities::KindSet::named(SWETS));
    swets.into_iter().filter(|id| store.get(*id).is_some_and(|swet| !super::swet::friendly(swet))).collect()
}

fn set_flag(data: &mut SynchedData, slot: u8, on: bool) {
    data.set(slot, EntityValue::Bool(on));
}

pub fn player_grown(data: &SynchedData) -> bool {
    data.boolean(PLAYER_GROWN)
}

pub fn sitting(data: &SynchedData) -> bool {
    data.boolean(SITTING)
}

fn type_name(data: &SynchedData) -> &str {
    match data.get(MOA_TYPE) {
        EntityValue::Text(_, name) => name,
        _ => "",
    }
}

fn kind(data: &SynchedData) -> Option<&'static MoaType> {
    moa_type(type_name(data))
}

pub fn set_type(data: &mut SynchedData, id: &str) {
    if let EntityValue::Text(serializer, _) = *data.get(MOA_TYPE) {
        data.set(MOA_TYPE, EntityValue::Text(serializer, id.to_owned()));
    }
}

/// `generateMoaUUID`; gives the one it has from then on.
pub fn own_uuid(data: &mut SynchedData) -> u128 {
    if let Some(uuid) = reference_of(data.get(MOA_UUID)) {
        return uuid;
    }
    let uuid = calcite_java::uuid::random_uuid().expect("the operating system provides random numbers");
    data.set(MOA_UUID, reference_value(Some(uuid)));
    uuid
}

pub fn set_last_rider(data: &mut SynchedData, rider: u128) {
    data.set(LAST_RIDER, reference_value(Some(rider)));
}

/// `getMaxJumps`: the attribute follows the type's count wherever that is asked for.
fn max_jumps(entity: &mut Entity) -> i32 {
    let default = kind(&entity.data).map_or(DEFAULT_JUMPS, |kind| kind.max_jumps);
    let Some(id) = attribute_id(MAX_JUMPS) else {
        return default;
    };
    let attributes = &mut mob_mut(&mut entity.behavior).living.attributes;
    attributes.ensure(id);
    if attributes.base(id) as i32 != default {
        attributes.set_base(id, f64::from(default));
    }
    attributes.value(id) as i32
}

/// `EntityUtil.shouldSwim`.
fn should_swim(entity: &Entity) -> bool {
    entity.fluid_height(|fluid| fluid == water()) > entity.fluid_jump_threshold() || entity.in_lava()
}

/// `canJump`: off the ground and out of the water, only while it has jumps left. Jumping there is what a rider's client
/// does, so the wait between two jumps never runs on the server.
pub fn can_jump(entity: &Entity) -> bool {
    entity.data.int(REMAINING_JUMPS) > 0 || entity.body.on_ground || should_swim(entity)
}

/// `getSpeed` and `getSteeringSpeed`, the same for a moa.
pub fn speed(entity: &Entity) -> f32 {
    let Some((mob, kind)) = state(entity).zip(kind(&entity.data)) else {
        return DEFAULT_SPEED;
    };
    (mob.living.attributes.value(MOVEMENT_SPEED) * f64::from(kind.speed)) as f32
}

pub fn air_speed(entity: &Entity) -> f32 {
    let ridden = !entity.passengers.is_empty() && super::super::is_saddled(entity);
    speed(entity) * if ridden { RIDDEN_AIR_SHARE } else { LOOSE_AIR_SHARE }
}

/// How high it stands of its type's height: half while it sits, and half as a baby.
pub fn height_factor(data: &SynchedData, baby: bool) -> f32 {
    let half = |lower: bool| if lower { 0.5 } else { 1.0 };
    half(sitting(data)) * half(baby)
}

pub fn dimensions(adult: Dimensions, factor: f32) -> Dimensions {
    Dimensions { height: adult.height * factor, eye_height: adult.eye_height * factor, ..adult }
}

pub fn rider_offset(data: &SynchedData) -> [f64; 3] {
    [0.0, if sitting(data) { SITTING_SEAT_DROP } else { SEAT_DROP }, 0.0]
}

fn moa_mut(entity: &mut Entity) -> Option<&mut Moa> {
    match super::aether_mut(entity) {
        Some(Aether::Moa(moa)) => Some(moa),
        _ => None,
    }
}

/// `Moa.tick` after the animal's own.
pub fn tick_end(entity: &mut Entity, effects: &mut Vec<Effect>) {
    super::winged::sink(entity, if entity.passengers.is_empty() { LOOSE_FALL } else { RIDDEN_FALL });
    if entity.body.on_ground {
        let jumps = max_jumps(entity);
        entity.data.set(REMAINING_JUMPS, EntityValue::Int(jumps));
    }
    mount::set_mount_jumping(&mut entity.data, false);
    let silent = entity.data.boolean(SILENT);
    let baby = state(entity).is_some_and(MobState::baby);
    if super::super::tick::alive(entity) {
        if entity.random.next_int_bounded(HEAL_CHANCE) == 0 && state(entity).is_some_and(|mob| mob.living.death_time == 0) {
            super::super::afflictions::heal(entity, 1.0);
        }
        if !baby && entity.passengers.is_empty() {
            lay(entity, silent, effects);
        }
    }
    if !baby {
        set_flag(&mut entity.data, HUNGRY, false);
        entity.data.set(AMOUNT_FED, EntityValue::Int(0));
    } else if !entity.data.boolean(HUNGRY) {
        if entity.random.next_int_bounded(HUNGER_CHANCE) == 0 {
            set_flag(&mut entity.data, HUNGRY, true);
        }
    } else if entity.random.next_int_bounded(GRUMBLE_CHANCE) == 0 {
        // Where its client shows it grumble.
        entity.random.next_double();
        entity.random.next_double();
    }
    let rider = mount::controlling(entity).and_then(|rider| rider.player);
    if rider.is_none() || reference_of(entity.data.get(RIDER)).is_none() {
        entity.data.set(RIDER, reference_value(rider));
    }
    flap(entity, effects);
    super::check_slow_fall(&mut entity.body);
}

fn lay(entity: &mut Entity, silent: bool, effects: &mut Vec<Effect>) {
    let Some(moa) = moa_mut(entity) else {
        return;
    };
    moa.egg_time -= 1;
    if moa.egg_time > 0 {
        return;
    }
    if let Some(kind) = kind(&entity.data) {
        let pitch = (entity.random.next_float() - entity.random.next_float()) * PITCH_SPREAD + 1.0;
        if !silent {
            effects.push(Effect::Sound(Footstep { sound: sound_id(EGG_SOUND).into(), volume: 1.0, pitch, position: entity.body.position }, NEUTRAL));
        }
        effects.extend(kind.egg().map(Effect::Drop));
    }
    let next = egg_time(&mut entity.random);
    if let Some(moa) = moa_mut(entity) {
        moa.egg_time = next;
    }
}

/// Its wings are heard even of a silent one.
fn flap(entity: &mut Entity, effects: &mut Vec<Effect>) {
    let aloft = !entity.body.on_ground && !should_swim(entity);
    super::flap(entity, (FLAP_SOUND, aloft), effects, |aether| match aether {
        Aether::Moa(moa) => Some(&mut moa.flap_cooldown),
        _ => None,
    });
}

/// `travel` of one that sits: it stays where it is, turned the way a mob in its saddle looks.
pub fn sitting_travel(entity: &mut Entity) -> Option<[f32; 3]> {
    if !sitting(&entity.data) {
        return None;
    }
    if let Some(rider) = mount::controlling(entity) {
        let yaw = rider.rotation[0];
        entity.body.rotation = rider.rotation;
        entity.body.head = yaw;
        mob_mut(&mut entity.behavior).living.y_body_rot = yaw;
    }
    Some([0.0, state(entity).map_or(0.0, |mob| mob.living.yya), 0.0])
}

/// `mobInteract` before a mount's own.
pub fn interact(entity: &mut Entity, player: &Interactor) -> Option<Interacted> {
    if !player_grown(&entity.data) {
        return None;
    }
    if held_is(player.held, NATURE_STAFF) {
        if player.secondary {
            let following = if reference_of(entity.data.get(FOLLOWING)).is_none() { Some(player.uuid) } else { None };
            entity.data.set(FOLLOWING, reference_value(following));
            return Some(Interacted { swing: Some(Swing::Predicted), held: Held::Kept, effects: Vec::new() });
        }
        let sits = !sitting(&entity.data);
        set_flag(&mut entity.data, SITTING, sits);
        return Some(Interacted { swing: Some(Swing::Predicted), held: Held::Worn, effects: Vec::new() });
    }
    if player.held.is_empty() || !in_item_tag(player.held.item, FOOD) {
        return None;
    }
    let mob = state(entity)?;
    if mob.baby() {
        let fed = entity.data.int(AMOUNT_FED);
        if !entity.data.boolean(HUNGRY) || fed >= MEALS {
            return None;
        }
        let fed = fed + 1;
        entity.data.set(AMOUNT_FED, EntityValue::Int(fed));
        set_age(entity, BABY_AGE + fed * AGE_STEP);
        set_flag(&mut entity.data, HUNGRY, false);
        let seen = Effect::Aether(Box::new(AetherEffect::MoaFed { player: player.uuid, main_hand: player.main_hand }));
        return Some(Interacted { swing: Some(Swing::Silent), held: Held::Consumed, effects: vec![seen] });
    }
    if super::super::living::health(&entity.data) >= mob.living.max_health() {
        return None;
    }
    super::super::afflictions::heal(entity, MEAL_HEALTH);
    Some(Interacted { swing: Some(Swing::Predicted), held: Held::Consumed, effects: Vec::new() })
}

fn set_age(entity: &mut Entity, age: i32) {
    let Entity { data, behavior, .. } = entity;
    if let Some(ageable) = mob_mut(behavior).kind.ageable_mut() {
        ageable.set_age(data, age);
    }
}

/// `MoaEggItem.getStackWithTags`: what an egg makes of the moa it spawned.
pub fn hatched_by_egg(entity: &mut Entity, egg: &ItemStack) {
    let Some(kind) = moa_mut(entity).and_then(|_| MoaType::of_egg(egg.item)) else {
        return;
    };
    set_age(entity, 0);
    set_type(&mut entity.data, &kind.id);
    set_flag(&mut entity.data, HUNGRY, false);
    set_flag(&mut entity.data, PLAYER_GROWN, true);
}

/// `finalizeSpawn` before the animal's own.
pub fn finalize_spawn(entity: &mut Entity) {
    own_uuid(&mut entity.data);
    if kind(&entity.data).is_none() {
        let drawn = random_type(&mut entity.random);
        set_type(&mut entity.data, drawn);
    }
}

fn uuid_tag(tag: &Compound, key: &str) -> Option<u128> {
    uuid_of(tag.get(key))
}

pub fn load(mob: &mut MobState, tag: &Compound, data: &mut SynchedData, random: &mut LegacyRandom) {
    if tag.get("MoaUUID").is_some() {
        data.set(MOA_UUID, reference_value(uuid_tag(tag, "MoaUUID")));
    }
    if tag.get("IsBaby").is_some()
        && let Some(ageable) = mob.kind.ageable_mut()
    {
        ageable.set_age(data, if tag.boolean("IsBaby").unwrap_or(false) { BABY_AGE } else { 0 });
    }
    let drawn = match tag.string("MoaType").and_then(moa_type) {
        Some(kind) => kind.id.as_str(),
        None => random_type(random),
    };
    set_type(data, drawn);
    for (key, slot) in [("Rider", RIDER), ("LastRider", LAST_RIDER)] {
        if let Some(uuid) = uuid_tag(tag, key) {
            data.set(slot, reference_value(Some(uuid)));
        }
    }
    for (key, slot) in [("RemainingJumps", REMAINING_JUMPS), ("AmountFed", AMOUNT_FED)] {
        if tag.get(key).is_some() {
            data.set(slot, EntityValue::Int(tag.int(key).unwrap_or(0)));
        }
    }
    for (key, slot) in [("Hungry", HUNGRY), ("PlayerGrown", PLAYER_GROWN), ("Sitting", SITTING)] {
        if tag.get(key).is_some() {
            set_flag(data, slot, tag.boolean(key).unwrap_or(false));
        }
    }
    if tag.get("Following").is_some() {
        data.set(FOLLOWING, reference_value(uuid_tag(tag, "Following")));
    }
}

pub fn save(moa: &Moa, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
    for (key, slot) in [("MoaUUID", MOA_UUID), ("Rider", RIDER), ("LastRider", LAST_RIDER), ("Following", FOLLOWING)] {
        if let Some(uuid) = reference_of(data.get(slot)) {
            put(key, Tag::from_uuid(uuid));
        }
    }
    put("IsBaby", Tag::Byte(i8::from(moa.animal.ageable.age < 0)));
    put("MoaType", Tag::String(kind(data).map_or(BLUE, |kind| &kind.id).to_owned()));
    put("RemainingJumps", Tag::Int(data.int(REMAINING_JUMPS)));
    put("AmountFed", Tag::Int(data.int(AMOUNT_FED)));
    for (key, slot) in [("Hungry", HUNGRY), ("PlayerGrown", PLAYER_GROWN), ("Sitting", SITTING)] {
        put(key, Tag::Byte(i8::from(data.boolean(slot))));
    }
}

/// `MoaFollowGoal`: after the player whose staff called it, while they are near.
#[derive(Default)]
struct MoaFollow {
    player: Option<i32>,
    calm_down: i32,
}

impl<'a> Goal<MobCtx<'a>> for MoaFollow {
    fn flags(&self) -> Flags {
        Flags::of(&[Flag::Move, Flag::Look])
    }

    fn trace_name(&self) -> &'static str {
        "MoaFollowGoal"
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        if self.calm_down > 0 {
            self.calm_down -= 1;
            return false;
        }
        let following = reference_of(mob.data.get(FOLLOWING));
        let position = mob.me.body.position;
        let player = Targeting::non_combat().range(FOLLOW_RANGE).ignore_line_of_sight().nearest_player(mob, position, |player| Some(player.uuid) == following);
        self.player = player.map(|player| player.glimpse.id);
        if let Some(player) = player
            && player.glimpse.distance_to_sqr(position) >= FOLLOW_NEAR
        {
            mob.controls.movement.set_wanted_position(player.glimpse.position, 1.0);
        }
        self.player.is_some()
    }

    fn can_continue_to_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        self.can_use(mob)
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>) {
        self.player = None;
        mob.stop_navigation();
        self.calm_down = reduced_tick_delay(FOLLOW_CALM);
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>) {
        let Some(player) = self.player.and_then(|id| mob.glimpse(id)) else {
            return;
        };
        let (body, controls) = mob.parts();
        let turn = [(body.max_head_y_rot() + EXTRA_HEAD_TURN) as f32, body.max_head_x_rot() as f32];
        controls.look.set_look_at_with([player.position[0], player.eye_y, player.position[2]], turn[0], turn[1]);
        if mob.distance_to_sqr(player.position) < FOLLOW_NEAR {
            mob.stop_navigation();
        } else {
            mob.move_to_seen(&player, 1.0);
        }
    }
}

/// `ContinuousMeleeAttackGoal`: with no path to its prey, it heads straight for it.
pub struct ContinuousMelee {
    pub melee: MeleeAttackGoal,
    pub speed: f64,
}

impl<'a> Goal<MobCtx<'a>> for ContinuousMelee {
    fn flags(&self) -> Flags {
        Goal::<MobCtx<'a>>::flags(&self.melee)
    }

    fn trace_name(&self) -> &'static str {
        "ContinuousMeleeAttackGoal"
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        if self.melee.can_use(mob) {
            return true;
        }
        if let Some(target) = mob.target().and_then(|id| mob.glimpse(id)) {
            mob.controls.movement.set_wanted_position(target.position, self.speed);
        }
        false
    }

    fn can_continue_to_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        self.melee.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &mut MobCtx<'a>) {
        self.melee.start(mob);
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>) {
        self.melee.stop(mob);
    }

    fn requires_update_every_tick(&self) -> bool {
        Goal::<MobCtx<'a>>::requires_update_every_tick(&self.melee)
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>) {
        self.melee.tick(mob);
    }
}

/// A target goal of a grown moa that a player raised, and that follows nobody.
struct Guards(NearestAttackableTargetGoal);

impl<'a> Goal<MobCtx<'a>> for Guards {
    fn flags(&self) -> Flags {
        Goal::<MobCtx<'a>>::flags(&self.0)
    }

    fn trace_name(&self) -> &'static str {
        "NearestAttackableTargetGoal"
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        self.0.can_use(mob) && player_grown(mob.data) && !mob.baby && reference_of(mob.data.get(FOLLOWING)).is_none()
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

    fn tick(&mut self, mob: &mut MobCtx<'a>) {
        self.0.tick(mob);
    }
}
