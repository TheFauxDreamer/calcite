//! Friends & Foes' mauler (`MaulerEntity`): a neutral beast of savannas, deserts and badlands. It hunts chickens,
//! rabbits, frogs and baby zombies, bites back when hurt, burrows into sand, dirt or grass for a while now and then
//! (invulnerable while it does), and stores the experience of enchanted things it is fed, growing with it, to give it
//! back in experience bottles.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use calcite_ai::{
    Flags, FloatGoal, Goal, HurtByTargetGoal, LeapAtTargetGoal, LookAtPlayerGoal, MeleeAttackGoal, NearestAttackableTargetGoal, Prey, RandomLookAroundGoal,
    RandomStrollGoal,
};
use calcite_data::attribute_ids::{ATTACK_DAMAGE, MAX_HEALTH, SCALE};
use calcite_data::{Block, entity_data_layout, entity_type_id, entry_id};
use calcite_items::{ItemStack, Value, registry_tag};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use super::super::ageable::Animal;
use super::super::fauna::Anger;
use super::super::interact::{Held, Interacted, Interactor, Swing};
use super::super::view::MobCtx;
use super::super::voice::{Voice, sound_id};
use super::super::{MobKind, MobState};
use crate::game::entities::data::{SILENT, SynchedData};
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::tick::Effect;
use crate::game::play::body::Footstep;

pub const MAULER: &str = "friendsandfoes:mauler";
pub const CLASS_NAME: &str = "MaulerEntity";
const OWNER: &str = CLASS_NAME;
const TYPE: &str = "TYPE";
const ANGER_TIME: &str = "ANGER_TIME";
const STORED_EXPERIENCE_POINTS: &str = "STORED_EXPERIENCE_POINTS";
const IS_MOVING: &str = "IS_MOVING";
const IS_BURROWED_DOWN: &str = "IS_BURROWED_DOWN";
const TICKS_UNTIL_NEXT_BURROWING_DOWN: &str = "TICKS_UNTIL_NEXT_BURROWING_DOWN";
const ANGER_END_TIME: &str = "ANGER_END_TIME";
const TYPE_KEY: &str = "Type";
const STORED_KEY: &str = "StoredExperiencePoints";
const BURROWED_KEY: &str = "IsBurrowedDown";
const NEXT_BURROW_KEY: &str = "TicksUntilNextBurrowingDown";
const BURROWED_TICKS_KEY: &str = "BurrowedDownTicks";
const SAVANNA: &str = "savanna";
const DESERT: &str = "desert";
const BADLANDS: &str = "badlands";
const BIOMES: &str = "minecraft:worldgen/biome";
const BADLANDS_BIOMES: [&str; 3] = ["minecraft:badlands", "minecraft:eroded_badlands", "minecraft:wooded_badlands"];
const DESERT_BIOME: &str = "minecraft:desert";
/// `MAXIMUM_STORED_EXPERIENCE_POINTS`, and the experience one bottle takes.
const MAX_STORED: i32 = 1395;
const BOTTLE_EXPERIENCE: i32 = 7;
/// `startPersistentAngerTimer`, and the burrowing cooldowns and times.
const ANGER_TICKS: (i32, i32) = (400, 1000);
pub const BURROW_COOLDOWN: (i32, i32) = (3000, 6000);
const BURROW_TICKS: (i32, i32) = (600, 1200);
/// `MaulerBurrowDownGoal.canUse`: one time in a thousand.
const BURROW_CHANCE: f32 = 0.999;
const BURROW_BLOCKS: [&str; 5] = ["minecraft:sand", "minecraft:red_sand", "minecraft:dirt", "minecraft:coarse_dirt", "minecraft:grass_block"];
/// `getSpeed`, which ignores the move control's.
const SPEED: f32 = 0.3;
const ANGRY_SPEED: f32 = 0.5;
const HEALTH: f32 = 20.0;
const DAMAGE: f32 = 8.0;
const SIZE_GROWTH: f32 = 1.25;
const GROWL_SOUND: &str = "friendsandfoes:entity.mauler.growl";
const HURT_SOUND: &str = "friendsandfoes:entity.mauler.hurt";
const DEATH_SOUND: &str = "friendsandfoes:entity.mauler.death";
const BITE_SOUND: &str = "friendsandfoes:entity.mauler.bite";
const BOTTLE_SOUND: &str = "minecraft:item.bottle.fill_dragonbreath";
const GROWL: (f32, (f32, f32)) = (0.5, (0.75, 0.85));
const HURT: (f32, (f32, f32)) = (0.5, (0.85, 0.95));
const BITE: (f32, (f32, f32)) = (0.2, (0.9, 0.95));
const STILL: f64 = 1.0e-4;
const STEP_VOLUME: f32 = 0.15;
const ENCHANT: &str = "minecraft:enchant";
const ENCHANT_PARTICLES: usize = 7;
const GLASS_BOTTLE: &str = "minecraft:glass_bottle";
const ENCHANTED_BOOK: &str = "minecraft:enchanted_book";
const EXPERIENCE_BOTTLE: &str = "minecraft:experience_bottle";
const ITEM_REGISTRY: &str = "minecraft:item";
const ENCHANTMENT_REGISTRY: &str = "minecraft:enchantment";
const CURSE: &str = "minecraft:curse";
const ENCHANTMENTS: &str = "minecraft:enchantments";
const STORED_ENCHANTMENTS: &str = "minecraft:stored_enchantments";
pub const PREY: &str = "friendsandfoes:mauler_prey";
const MELEE_SPEED: f64 = 0.5;
const LEAP: f32 = 0.4;
const STROLL_SPEED: f64 = 0.6;
const LOOK_DISTANCE: f32 = 10.0;
const PREY_INTERVAL: i32 = 10;

#[derive(Default)]
pub struct Mauler {
    pub animal: Animal,
    pub anger: Anger,
    pub state: MaulerState,
}

/// What the mauler keeps beyond its synched data: its burrowing goal's own state, which F&F reaches from outside the
/// goal, and whether it was angry as its tick began.
#[derive(Default)]
pub struct MaulerState {
    pub burrowed_ticks: i32,
    pub block_under: Option<Block>,
    /// `MaulerBurrowDownGoal.isRunning`, which `stop` clears however it is called.
    pub burrowing: bool,
    pub angry: bool,
    /// `setPermanentlyInvulnerable` from its goals, which reach the entity at the end of its `aiStep`.
    pub invulnerable: Option<bool>,
    /// Its size as of its last `setSize`, which refreshes its box: what it stores since doesn't show until then.
    pub refreshed_size: Option<f32>,
    /// `IS_BURROWED_DOWN` as its goals last set it this tick, before the entity data takes it.
    pub burrowed_now: Option<bool>,
}

/// Whether it is burrowed, as its goals see it: what they set this tick, else its entity data.
fn is_burrowed(mob: &MobCtx) -> bool {
    mob.fnf.mauler.as_deref().and_then(|state| state.burrowed_now).unwrap_or_else(|| burrowed(mob.data))
}

fn set_burrowed_now(mob: &mut MobCtx, burrowed: bool) {
    mob.synched.push((slot(IS_BURROWED_DOWN), EntityValue::Bool(burrowed)));
    if let Some(state) = mob.fnf.mauler.as_deref_mut() {
        state.burrowed_now = Some(burrowed);
    }
}

pub fn kind() -> Option<usize> {
    entity_type_id(MAULER)
}

fn slot(field: &str) -> u8 {
    static SLOTS: LazyLock<Mutex<HashMap<String, u8>>> = LazyLock::new(Default::default);
    let mut slots = SLOTS.lock().expect("the mauler slot cache is never poisoned");
    *slots.entry(field.to_owned()).or_insert_with(|| {
        let kind = kind().expect("a mauler exists where one is asked about");
        let position = entity_data_layout(kind).iter().position(|slot| slot.owner == OWNER && slot.field == field);
        position.unwrap_or_else(|| panic!("the mauler has {field} in its entity data")) as u8
    })
}

fn serializer(field: &str) -> i32 {
    let kind = kind().expect("a mauler exists where one is asked about");
    i32::from(entity_data_layout(kind)[usize::from(slot(field))].serializer)
}

/// Where its anger's end time is kept, for the neutral mobs' clock.
pub fn anger_slot() -> u8 {
    slot(ANGER_END_TIME)
}

pub fn is_mauler(entity: &Entity) -> bool {
    kind() == Some(entity.kind)
}

fn mauler_mut(entity: &mut Entity) -> Option<&mut Mauler> {
    match &mut entity.behavior {
        Behavior::Mob(mob) => match &mut mob.kind {
            MobKind::Fnf(fnf) => fnf.mauler_mut(),
            _ => None,
        },
        _ => None,
    }
}

pub fn burrowed(data: &SynchedData) -> bool {
    data.boolean(slot(IS_BURROWED_DOWN))
}

fn set_burrowed(data: &mut SynchedData, burrowed: bool) {
    data.set(slot(IS_BURROWED_DOWN), EntityValue::Bool(burrowed));
}

fn moving(data: &SynchedData) -> bool {
    data.boolean(slot(IS_MOVING))
}

fn stored(data: &SynchedData) -> i32 {
    data.int(slot(STORED_EXPERIENCE_POINTS))
}

fn set_stored(data: &mut SynchedData, points: i32) {
    data.set(slot(STORED_EXPERIENCE_POINTS), EntityValue::Int(points));
}

fn ticks_until_burrow(data: &SynchedData) -> i32 {
    data.int(slot(TICKS_UNTIL_NEXT_BURROWING_DOWN))
}

fn set_ticks_until_burrow(data: &mut SynchedData, ticks: i32) {
    data.set(slot(TICKS_UNTIL_NEXT_BURROWING_DOWN), EntityValue::Int(ticks));
}

fn type_name(data: &SynchedData) -> String {
    match data.get(slot(TYPE)) {
        EntityValue::Text(_, name) => name.clone(),
        _ => SAVANNA.to_owned(),
    }
}

fn set_type(data: &mut SynchedData, name: &str) {
    data.set(slot(TYPE), EntityValue::Text(serializer(TYPE), name.to_owned()));
}

/// `Type.fromName`: one of its three, or the savanna's.
fn known_type(name: &str) -> &'static str {
    [BADLANDS, DESERT, SAVANNA].into_iter().find(|known| *known == name).unwrap_or(SAVANNA)
}

/// `startPersistentAngerTimer`: 20 to 50 seconds, kept both as the time left and as an end time.
pub fn anger_ticks(entity: &mut Entity) -> i64 {
    let ticks = entity.random.next_int_between_inclusive(ANGER_TICKS.0, ANGER_TICKS.1);
    entity.data.set(slot(ANGER_TIME), EntityValue::Int(ticks));
    i64::from(ticks)
}

/// The constructor's `defineSynchedData`: its first wait before burrowing is drawn as it is made, before anything can
/// seed its random (the parity agent seeds it once the constructor returns), so from a random of its own here.
pub fn constructed(entity: &mut Entity) {
    if !is_mauler(entity) {
        return;
    }
    let mut unseeded = calcite_random::LegacyRandom::new(calcite_random::unique_seed());
    let ticks = unseeded.next_int_between_inclusive(BURROW_COOLDOWN.0, BURROW_COOLDOWN.1);
    entity.data.redefine(slot(TICKS_UNTIL_NEXT_BURROWING_DOWN), EntityValue::Int(ticks));
}

/// `ChickenEntityMixin` and `RabbitEntityMixin`: chickens (1.4) and rabbits (2.2) flee a mauler that isn't burrowed,
/// within ten blocks, from the goal F&F adds after the chicken's panic and the rabbit's fear of wolves.
pub fn prey_flees(mob: &mut MobState, priority: i32, speed: f64) {
    if !crate::modded::friendsandfoes::present() {
        return;
    }
    mob.selectors.goals.add_goal(priority, Box::new(calcite_ai::AvoidEntityGoal::new(calcite_ai::Threats::Maulers, PREY_FLEE_DISTANCE, speed, speed)));
}

pub const CHICKEN_FLEE: (i32, f64) = (2, 1.4);
pub const RABBIT_FLEE: (i32, f64) = (4, 2.2);
const PREY_FLEE_DISTANCE: f32 = 10.0;

/// `registerGoals`: everything but floating and its bite waits while it is burrowed.
pub fn register_goals(mob: &mut MobState) {
    let goals = &mut mob.selectors.goals;
    goals.add_goal(1, Box::new(FloatGoal::new()));
    goals.add_goal(2, Box::new(LeapAtTargetGoal::new(LEAP)));
    goals.add_goal(3, Box::new(MaulerMelee(MeleeAttackGoal::new(MELEE_SPEED, true))));
    goals.add_goal(4, Box::new(Unburrowed(RandomStrollGoal::water_avoiding(STROLL_SPEED))));
    goals.add_goal(5, Box::new(Unburrowed(LookAtPlayerGoal::new(LOOK_DISTANCE))));
    goals.add_goal(6, Box::new(Unburrowed(RandomLookAroundGoal::default())));
    goals.add_goal(7, Box::new(BurrowDown));
    let targets = &mut mob.selectors.targets;
    targets.add_goal(1, Box::new(HurtByTargetGoal::alerting_others(&[])));
    targets.add_goal(2, Box::new(NearestAttackableTargetGoal::with(Prey::Mod(PREY), PREY_INTERVAL, true, None)));
}

/// `MaulerWanderAroundFarGoal`, `MaulerLookAtEntityGoal` and `MaulerLookAroundGoal`: the goal, but not while burrowed.
struct Unburrowed<G>(G);

impl<'a, G: Goal<MobCtx<'a>>> Goal<MobCtx<'a>> for Unburrowed<G> {
    fn flags(&self) -> Flags {
        self.0.flags()
    }

    fn trace_name(&self) -> &'static str {
        self.0.trace_name()
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        !is_burrowed(mob) && self.0.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        self.0.can_continue_to_use(mob)
    }

    fn is_interruptable(&self) -> bool {
        self.0.is_interruptable()
    }

    fn start(&mut self, mob: &mut MobCtx<'a>) {
        self.0.start(mob);
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>) {
        self.0.stop(mob);
    }

    fn requires_update_every_tick(&self) -> bool {
        self.0.requires_update_every_tick()
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>) {
        self.0.tick(mob);
    }
}

/// `MaulerMeleeAttackGoal`: starting, it comes up from the ground; burrowed, it doesn't fight.
struct MaulerMelee(MeleeAttackGoal);

impl<'a> Goal<MobCtx<'a>> for MaulerMelee {
    fn flags(&self) -> Flags {
        Goal::<MobCtx<'a>>::flags(&self.0)
    }

    fn trace_name(&self) -> &'static str {
        "MaulerMeleeAttackGoal"
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        self.0.can_use(mob)
    }

    fn can_continue_to_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        self.0.can_continue_to_use(mob)
    }

    fn start(&mut self, mob: &mut MobCtx<'a>) {
        if is_burrowed(mob) {
            stop_burrowing(mob);
        }
        self.0.start(mob);
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>) {
        self.0.stop(mob);
    }

    fn requires_update_every_tick(&self) -> bool {
        Goal::<MobCtx<'a>>::requires_update_every_tick(&self.0)
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>) {
        if !is_burrowed(mob) {
            self.0.tick(mob);
        }
    }
}

/// `MaulerBurrowDownGoal`. Its sounds and particles follow the client's animation, whose clock never starts on the
/// server in time to give any: here it only counts down, every other tick.
struct BurrowDown;

impl BurrowDown {
    fn note_block_under(mob: &mut MobCtx) {
        let [x, y, z] = mob.me.body.block_position();
        let under = mob.me.world.levels[mob.me.level].block([x, y - 1, z]).block();
        if let Some(state) = mob.fnf.mauler.as_deref_mut() {
            state.block_under = Some(under);
        }
    }
}

impl<'a> Goal<MobCtx<'a>> for BurrowDown {
    fn flags(&self) -> Flags {
        Flags::NONE
    }

    fn trace_name(&self) -> &'static str {
        "MaulerBurrowDownGoal"
    }

    fn can_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        if is_burrowed(mob) {
            Self::note_block_under(mob);
            return true;
        }
        let angry = mob.fnf.mauler.as_deref().is_some_and(|state| state.angry);
        if angry || mob.me.world.levels[mob.me.level].is_dark_outside() || mob.navigation.path.is_in_progress() || mob.random.next_float() < BURROW_CHANCE {
            return false;
        }
        if ticks_until_burrow(mob.data) > 0 {
            return false;
        }
        Self::note_block_under(mob);
        mob.fnf.mauler.as_deref().and_then(|state| state.block_under).is_some_and(|under| BURROW_BLOCKS.iter().any(|name| Block::from_name(name) == Some(under)))
    }

    fn can_continue_to_use(&mut self, mob: &mut MobCtx<'a>) -> bool {
        mob.fnf.mauler.as_deref().is_some_and(|state| state.burrowed_ticks > 0)
    }

    fn start(&mut self, mob: &mut MobCtx<'a>) {
        mob.navigation.path.set_speed_modifier(0.0);
        mob.navigation.path.stop();
        let fresh = mob.fnf.mauler.as_deref().is_some_and(|state| state.burrowed_ticks == 0);
        let ticks = fresh.then(|| mob.random.next_int_between_inclusive(BURROW_TICKS.0, BURROW_TICKS.1));
        if let Some(state) = mob.fnf.mauler.as_deref_mut() {
            state.burrowing = true;
            if let Some(ticks) = ticks {
                state.burrowed_ticks = ticks;
            }
        }
        set_burrowed_now(mob, true);
        if let Some(state) = mob.fnf.mauler.as_deref_mut() {
            state.invulnerable = Some(true);
        }
    }

    fn stop(&mut self, mob: &mut MobCtx<'a>) {
        stop_burrowing(mob);
    }

    fn tick(&mut self, mob: &mut MobCtx<'a>) {
        if let Some(state) = mob.fnf.mauler.as_deref_mut() {
            state.burrowed_ticks -= 1;
        }
    }
}

/// `MaulerBurrowDownGoal.stop`, which its melee goal and its hurt call from outside too: up, vulnerable, and waiting
/// three to five minutes before it may burrow again.
fn stop_burrowing(mob: &mut MobCtx) {
    if let Some(state) = mob.fnf.mauler.as_deref_mut() {
        state.burrowing = false;
        state.invulnerable = Some(false);
    }
    set_burrowed_now(mob, false);
    let ticks = mob.random.next_int_between_inclusive(BURROW_COOLDOWN.0, BURROW_COOLDOWN.1);
    mob.synched.push((slot(TICKS_UNTIL_NEXT_BURROWING_DOWN), EntityValue::Int(ticks)));
}

/// `hurtServer`, before the animal's own: a burrowing mauler comes up first.
pub fn hurt(entity: &mut Entity) {
    let Some(mauler) = mauler_mut(entity) else {
        return;
    };
    if !mauler.state.burrowing {
        return;
    }
    mauler.state.burrowing = false;
    entity.invulnerable = false;
    set_burrowed(&mut entity.data, false);
    let ticks = entity.random.next_int_between_inclusive(BURROW_COOLDOWN.0, BURROW_COOLDOWN.1);
    set_ticks_until_burrow(&mut entity.data, ticks);
}

/// `getSize`: it grows a quarter for each 279 points it stores, up to two and a quarter.
fn size(data: &SynchedData) -> f32 {
    1.0 + stored(data) as f32 / MAX_STORED as f32 * SIZE_GROWTH
}

/// `setSize`: its scale, health and bite follow its size, and its box is refreshed.
fn set_size(entity: &mut Entity) {
    let size = size(&entity.data);
    if let Some(mauler) = mauler_mut(entity) {
        mauler.state.refreshed_size = Some(size);
    }
    if let Behavior::Mob(mob) = &mut entity.behavior {
        let attributes = &mut mob.living.attributes;
        attributes.set_base(SCALE, f64::from(size));
        attributes.set_base(MAX_HEALTH, f64::from((HEALTH * size) as i32));
        attributes.set_base(ATTACK_DAMAGE, f64::from(DAMAGE * (size / 2.0)));
    }
}

/// `finalizeSpawn`, before the animal's own: its coat by the biome, its size by what it stores.
pub fn finalize_spawn(entity: &mut Entity, biome: Option<u32>) {
    let is = |name: &str| biome.is_some() && entry_id(BIOMES, name) == biome;
    let coat = if is(DESERT_BIOME) {
        DESERT
    } else if BADLANDS_BIOMES.iter().any(|name| is(name)) {
        BADLANDS
    } else {
        SAVANNA
    };
    set_type(&mut entity.data, coat);
    set_size(entity);
}

/// `MaulerEntity.tick`, before the entity's own: gone if the config turns it off; its size kept; whether it is angry
/// this tick.
pub fn tick_start(entity: &mut Entity, game_time: i64, effects: &mut Vec<Effect>) {
    if !is_mauler(entity) {
        return;
    }
    if !crate::modded::friendsandfoes::config::config().enable_mauler {
        effects.push(Effect::Discard);
    }
    set_size(entity);
    if let Some(mauler) = mauler_mut(entity) {
        mauler.state.burrowed_now = None;
    }
    let angry = super::super::fauna::is_angry(super::super::fauna::anger_end(&entity.data, anger_slot()), game_time);
    if let Some(mauler) = mauler_mut(entity) {
        mauler.state.angry = angry;
    }
}

/// `MaulerEntity.tick`, after the entity's own: its wait before burrowing runs down.
pub fn tick_end(entity: &mut Entity) {
    if !is_mauler(entity) {
        return;
    }
    let ticks = ticks_until_burrow(&entity.data);
    if ticks > 0 {
        set_ticks_until_burrow(&mut entity.data, ticks - 1);
    }
}

/// `aiStep`, after the animal's own, but for its anger, which the neutral mobs' code keeps: burrowed, it stands still;
/// it is moving while its path runs.
pub fn ai_step(entity: &mut Entity) {
    if !is_mauler(entity) {
        return;
    }
    let burrowed = burrowed(&entity.data);
    let Behavior::Mob(mob) = &mut entity.behavior else {
        return;
    };
    if burrowed {
        mob.navigation.path.set_speed_modifier(0.0);
        mob.navigation.path.stop();
    }
    let in_progress = mob.navigation.path.is_in_progress();
    let invulnerable = match &mut mob.kind {
        MobKind::Fnf(fnf) => fnf.mauler_mut().and_then(|mauler| mauler.state.invulnerable.take()),
        _ => None,
    };
    if let Some(invulnerable) = invulnerable {
        entity.invulnerable = invulnerable;
    }
    entity.data.set(slot(IS_MOVING), EntityValue::Bool(in_progress));
}

/// `getDefaultDimensions`: its age scale is its size, on top of the scale attribute it also sets to its size.
pub fn dimensions(adult: crate::physics::Dimensions, state: &MaulerState) -> crate::physics::Dimensions {
    adult.scaled(state.refreshed_size.unwrap_or(1.0))
}

/// `getSpeed`: faster while angry.
pub fn speed(state: &MaulerState) -> f32 {
    if state.angry { ANGRY_SPEED } else { SPEED }
}

/// `isPushable` and `doPush`: not while burrowed.
pub fn pushes(entity: &Entity) -> bool {
    !(is_mauler(entity) && burrowed(&entity.data))
}

pub fn voice(voice: Voice) -> Option<u32> {
    match voice {
        Voice::Death => Some(sound_id(DEATH_SOUND)),
        Voice::Ambient => Some(sound_id(GROWL_SOUND)),
        Voice::Hurt => Some(sound_id(HURT_SOUND)),
        Voice::Step | Voice::Eat => None,
    }
}

fn sound_at(data: &SynchedData, position: [f64; 3], sound: &str, (volume, pitch): (f32, (f32, f32))) -> Option<Effect> {
    let pitch = super::random::generate_float(pitch.0, pitch.1);
    if data.boolean(SILENT) {
        return None;
    }
    let step = Footstep { sound: sound_id(sound).into(), volume, pitch, position };
    Some(Effect::Sound(step, crate::game::sounds::NEUTRAL))
}

/// `playAmbientSound`: a growl, unless it runs at something angry or lies burrowed.
pub fn ambient_sound(state: &MaulerState, data: &SynchedData, position: [f64; 3]) -> Option<Effect> {
    if state.angry && moving(data) || burrowed(data) {
        return None;
    }
    sound_at(data, position, GROWL_SOUND, GROWL)
}

/// `playHurtSound`.
pub fn hurt_sound(data: &SynchedData, position: [f64; 3]) -> Option<Effect> {
    sound_at(data, position, HURT_SOUND, HURT)
}

/// `playStepSound`: the block's, then a bite as it runs angry along the ground.
pub fn step(entity: &mut Entity, state: calcite_data::BlockState, position: [f64; 3]) -> Vec<Footstep> {
    let mut steps = Vec::new();
    let sounds = state.sounds();
    if let Some(sound) = sounds.step_sound {
        steps.push(Footstep { sound: sound.into(), volume: sounds.volume * STEP_VOLUME, pitch: sounds.pitch, position });
    }
    let angry = super::super::state(entity).and_then(|mob| match &mob.kind {
        MobKind::Fnf(fnf) => fnf.mauler().map(|mauler| mauler.state.angry),
        _ => None,
    });
    if angry == Some(true) && moving(&entity.data) && entity.body.on_ground && entity.body.delta[1] <= STILL {
        let pitch = super::random::generate_float(BITE.1.0, BITE.1.1);
        steps.push(Footstep { sound: sound_id(BITE_SOUND).into(), volume: BITE.0, pitch, position });
    }
    steps
}

/// `doHurtTarget`: burrowed, it misses; else its bite is a plain mob attack, as hard as its attack damage.
pub fn bites(data: &SynchedData) -> bool {
    !burrowed(data)
}

impl Mauler {
    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        self.anger.save(data, anger_slot(), put);
        put(TYPE_KEY, Tag::String(type_name(data)));
        put(STORED_KEY, Tag::Int(stored(data)));
        put(BURROWED_KEY, Tag::Byte(i8::from(burrowed(data))));
        put(NEXT_BURROW_KEY, Tag::Int(ticks_until_burrow(data)));
        if burrowed(data) && self.state.burrowed_ticks > 0 {
            put(BURROWED_TICKS_KEY, Tag::Int(self.state.burrowed_ticks));
        }
    }

    /// `readAdditionalSaveData`: a burrowed mauler loaded with time left to stay down is invulnerable again.
    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData) -> bool {
        self.anger.load(tag, data, anger_slot());
        let coat = tag.string(TYPE_KEY).map_or_else(|| type_name(data), str::to_owned);
        set_type(data, known_type(&coat));
        set_stored(data, tag.int(STORED_KEY).unwrap_or_else(|| stored(data)));
        let burrowed_now = tag.boolean(BURROWED_KEY).unwrap_or_else(|| burrowed(data));
        set_burrowed(data, burrowed_now);
        set_ticks_until_burrow(data, tag.int(NEXT_BURROW_KEY).unwrap_or_else(|| ticks_until_burrow(data)));
        let ticks = if burrowed_now { tag.int(BURROWED_TICKS_KEY).unwrap_or(0) } else { 0 };
        if ticks != 0 {
            self.state.burrowed_ticks = ticks;
        }
        ticks != 0
    }
}

/// `getExperiencePoints`: what its enchantments (a book's stored ones), curses aside, cost at least.
fn experience_of(stack: &ItemStack) -> i32 {
    let book = entry_id(ITEM_REGISTRY, ENCHANTED_BOOK) == Some(stack.item);
    let component = if book { STORED_ENCHANTMENTS } else { ENCHANTMENTS };
    let Some(Value::Map(entries)) = stack.component(component) else {
        return 0;
    };
    let curses = registry_tag(ENCHANTMENT_REGISTRY, CURSE);
    entries
        .iter()
        .filter_map(|(enchantment, level)| match (enchantment, level) {
            (Value::Reference(id), Value::Int(level)) => Some((*id, *level)),
            _ => None,
        })
        .filter(|(id, _)| !curses.as_ref().is_some_and(|curses| curses.contains(id)))
        .map(|(id, level)| calcite_items::enchanting::min_cost(id, level))
        .sum()
}

/// `mobInteract`, before the animal's own: calm, it takes an enchanted thing from a sneaking player for its
/// experience, or fills glass bottles with what it stores.
pub fn interact(entity: &mut Entity, player: &Interactor) -> Option<Interacted> {
    if !is_mauler(entity) {
        return None;
    }
    let angry = super::super::state(entity).and_then(|mob| match &mob.kind {
        MobKind::Fnf(fnf) => fnf.mauler().map(|mauler| mauler.state.angry),
        _ => None,
    }) == Some(true);
    let held = player.held;
    let book = entry_id(ITEM_REGISTRY, ENCHANTED_BOOK) == Some(held.item);
    let enhanced = !angry && player.secondary && !held.is_empty() && (held.is_enchanted() || book);
    let outcome = if enhanced {
        feed(entity, player)?
    } else if !angry && entry_id(ITEM_REGISTRY, GLASS_BOTTLE) == Some(held.item) && !held.is_empty() {
        bottle(entity, player)?
    } else {
        return None;
    };
    let (held, mut effects) = outcome;
    effects.push(super::glare::interact_event(entity));
    Some(Interacted { swing: Some(Swing::Predicted), held, effects })
}

/// `tryToInteractWithEnhancedItem`.
fn feed(entity: &mut Entity, player: &Interactor) -> Option<(Held, Vec<Effect>)> {
    let points = stored(&entity.data);
    if points >= MAX_STORED {
        return None;
    }
    if let Behavior::Mob(mob) = &mut entity.behavior {
        mob.persistence_required = true;
    }
    set_stored(&mut entity.data, (points + experience_of(player.held)).min(MAX_STORED));
    let held = match (player.infinite, player.held.is_stackable()) {
        (true, _) => Held::Kept,
        (false, true) => Held::Consumed,
        (false, false) => Held::Swapped(None),
    };
    let mut effects: Vec<Effect> = sound_at(&entity.data, entity.body.position, BITE_SOUND, BITE).into_iter().collect();
    effects.extend(enchant_particles(entity));
    Some((held, effects))
}

/// `tryToInteractWithGlassBottle`: as many bottles as it has experience for, seven points each.
fn bottle(entity: &mut Entity, player: &Interactor) -> Option<(Held, Vec<Effect>)> {
    let points = stored(&entity.data);
    if points < BOTTLE_EXPERIENCE {
        return None;
    }
    if let Behavior::Mob(mob) = &mut entity.behavior {
        mob.persistence_required = true;
    }
    let count = (points / BOTTLE_EXPERIENCE).min(player.held.count);
    let left = player.held.copy_with_count(player.held.count - count);
    let bottles = crate::game::entities::default_stack(EXPERIENCE_BOTTLE)?.copy_with_count(count);
    set_stored(&mut entity.data, points - count * BOTTLE_EXPERIENCE);
    let effects = if entity.data.boolean(SILENT) {
        Vec::new()
    } else {
        vec![Effect::Sound(Footstep { sound: sound_id(BOTTLE_SOUND).into(), volume: 1.0, pitch: 1.0, position: entity.body.position }, crate::game::sounds::NEUTRAL)]
    };
    Some((Held::SwappedAndGiven(Some(left).filter(|left| left.count > 0), bottles), effects))
}

/// `spawnParticles(ENCHANT, 7)`.
fn enchant_particles(entity: &mut Entity) -> Vec<Effect> {
    let size = entity.size();
    let (width, height) = (f64::from(size.width), f64::from(size.height));
    (0..ENCHANT_PARTICLES)
        .map(|_| {
            let [x, y, z] = entity.body.position;
            let random = &mut entity.random;
            let at = [x + width * (2.0 * random.next_double() - 1.0), y + height * random.next_double() + 0.5, z + width * (2.0 * random.next_double() - 1.0)];
            let spread = [random.next_gaussian() * 0.02, random.next_gaussian() * 0.02, random.next_gaussian() * 0.02];
            Effect::particles(ENCHANT, at, 1, spread.map(|axis| axis as f32), 1.0)
        })
        .collect()
}
