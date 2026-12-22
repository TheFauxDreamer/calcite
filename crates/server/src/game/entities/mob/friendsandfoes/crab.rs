//! Friends & Foes' crab (`CrabEntity`): a brain-driven `Animal` that climbs walls, comes in three sizes, waves at
//! players, dances to jukeboxes, and lays eggs in sand near its home instead of having young.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use calcite_ai::brain::{GlobalPos, Memory, MemoryKind};
use calcite_data::{BlockState, entity_data_layout, entity_type_id};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use super::super::ageable::{Animal, in_item_tag};
use super::super::voice::{Voice, sound_id};
use crate::game::entities::data::{SILENT, SynchedData};
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::tick::Effect;
use crate::game::play::body::Footstep;
use crate::physics::Dimensions;

pub const CRAB: &str = "friendsandfoes:crab";
const OWNER: &str = "CrabEntity";
const POSE: &str = "ENTITY_POSE";
const CLIMBING_WALL: &str = "IS_CLIMBING_WALL";
const SIZE: &str = "SIZE";
const HAS_EGG: &str = "HAS_EGG";
const DANCING: &str = "IS_DANCING";
const TEMPT_ITEMS: &str = "friendsandfoes:crab_tempt_items";
const BURROW_SPOT_BLOCKS: &str = "friendsandfoes:crab_burrow_spot_blocks";
const CLAW: &str = "friendsandfoes:crab_claw";
const HURT_SOUND: &str = "friendsandfoes:entity.crab.hurt";
const DEATH_SOUND: &str = "friendsandfoes:entity.crab.death";
const STEP_SOUND: &str = "friendsandfoes:entity.crab.step";
pub const LAY_EGG_SOUND: &str = "friendsandfoes:entity.crab.lay_egg";
const STEP_VOLUME: f32 = 0.125;
const STEP_PITCH_SPREAD: f32 = 0.2;
/// `nextStep`: a crab steps every 0.175 blocks it walks.
pub const STRIDE: f32 = 0.175;
/// `getSpeed`, which ignores the move control's speed.
const ADULT_SPEED: f32 = 0.225;
const BABY_SPEED: f32 = 0.1125;
const BABY_SCALE: f32 = 0.3;
/// `onClimbable`: a crab against a wall climbs once it has been against it this long.
const CLIMB_AFTER: i32 = 8;
const CLIMBING_STEP_EVERY: i32 = 6;
const CLIMBING_FALL: f64 = 0.33f32 as f64;
const MOVING: f64 = 0.01;
const DANCE_CHECK_EVERY: i32 = 20;
const JUKEBOX: &str = "minecraft:jukebox";
const JUKEBOX_PLAY: &str = "minecraft:jukebox_play";
/// `CrabBrain.WAVE_COOLDOWN_PROVIDER`: 20 to 40 seconds.
const WAVE_COOLDOWN: (i32, i32) = (400, 800);
const CLAW_DROP_HEIGHT: f64 = 1.0;
const LOOK_FROM_CENTER: i32 = 10;

pub const HAS_EGG_MEMORY: Memory<bool> = Memory::of(MemoryKind::CrabHasEgg);
pub const DANCING_MEMORY: Memory<bool> = Memory::of(MemoryKind::CrabIsDancing);
pub const BURROW: Memory<GlobalPos> = Memory::of(MemoryKind::CrabBurrowPos);
pub const WAVE_COOLDOWN_MEMORY: Memory<i32> = Memory::of(MemoryKind::CrabWaveCooldown);

/// `FriendsAndFoesEntityPose`, as the crab uses it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pose {
    Idle = 0,
    Wave = 4,
    Dance = 5,
}

/// `CrabSize`: its name and how it scales the crab.
const SIZES: [(&str, f32); 3] = [("small", 0.9), ("medium", 0.95), ("big", 1.0)];
const DEFAULT_SIZE: usize = 2;

#[derive(Default)]
pub struct Crab {
    pub animal: Animal,
    pub state: CrabState,
}

/// What the crab keeps beyond its synched data, which its brain reads too.
#[derive(Default)]
pub struct CrabState {
    pub home: [f64; 3],
    pub climbing_ticks: i32,
    pub jukebox: Option<[i32; 3]>,
}

impl CrabState {
    pub fn on_climbable(&self, data: &SynchedData) -> bool {
        self.climbing_ticks > CLIMB_AFTER && climbing_wall(data)
    }
}

/// The constructor: F&F's climbing navigation, water no worse than land and doors shut to it, and a look control that
/// turns its head smoothly. Its path costs are the mob's in Java, so they outlast the navigation it swaps in.
pub fn constructed(mob: &mut super::super::MobState) {
    mob.navigation = super::super::navigation::Navigation::of(calcite_pathfinding::NavigationKind::ModWallClimber, &mob.living);
    for (path_type, malus) in [
        (calcite_pathfinding::PathType::Water, 0.0),
        (calcite_pathfinding::PathType::DoorIronClosed, -1.0),
        (calcite_pathfinding::PathType::DoorWoodClosed, -1.0),
        (calcite_pathfinding::PathType::DoorOpen, -1.0),
    ] {
        mob.navigation.malus.set(path_type, malus);
    }
    mob.controls.look.style = calcite_ai::LookStyle::SmoothSwimming { max_y_rot_from_center: LOOK_FROM_CENTER };
}

pub fn kind() -> Option<usize> {
    entity_type_id(CRAB)
}

/// A slot of the crab's entity data, found by name, as a modpack build numbers its own.
fn slot(field: &str) -> u8 {
    static SLOTS: LazyLock<Mutex<HashMap<String, u8>>> = LazyLock::new(Default::default);
    let mut slots = SLOTS.lock().expect("the crab slot cache is never poisoned");
    *slots.entry(field.to_owned()).or_insert_with(|| {
        let kind = kind().expect("a crab exists where one is asked about");
        let position = entity_data_layout(kind).iter().position(|slot| slot.owner == OWNER && slot.field == field);
        position.unwrap_or_else(|| panic!("the crab has {field} in its entity data")) as u8
    })
}

fn serializer(field: &str) -> i32 {
    let kind = kind().expect("a crab exists where one is asked about");
    i32::from(entity_data_layout(kind)[usize::from(slot(field))].serializer)
}

pub fn pose_value(pose: Pose) -> (u8, EntityValue) {
    (slot(POSE), EntityValue::Id(serializer(POSE), pose as i32))
}

pub fn climbing_wall(data: &SynchedData) -> bool {
    data.boolean(slot(CLIMBING_WALL))
}

pub fn has_egg(data: &SynchedData) -> bool {
    data.boolean(slot(HAS_EGG))
}

pub fn has_egg_value(has: bool) -> (u8, EntityValue) {
    (slot(HAS_EGG), EntityValue::Bool(has))
}

pub fn dancing(data: &SynchedData) -> bool {
    data.boolean(slot(DANCING))
}

fn size(data: &SynchedData) -> usize {
    match data.get(slot(SIZE)) {
        EntityValue::Text(_, name) => SIZES.iter().position(|(size, _)| size == name).unwrap_or(DEFAULT_SIZE),
        _ => DEFAULT_SIZE,
    }
}

fn set_size(data: &mut SynchedData, size: usize) {
    data.set(slot(SIZE), EntityValue::Text(serializer(SIZE), SIZES[size].0.to_owned()));
}

/// `getAgeScale`: its size, and less again for a baby.
pub fn dimensions(adult: Dimensions, baby: bool, data: &SynchedData) -> Dimensions {
    let scale = SIZES[size(data)].1;
    adult.scaled(if baby { scale * BABY_SCALE } else { scale })
}

pub fn speed(baby: bool) -> f32 {
    if baby { BABY_SPEED } else { ADULT_SPEED }
}

pub fn is_food(item: u32) -> bool {
    in_item_tag(item, TEMPT_ITEMS)
}

pub fn burrow_spot_block(state: BlockState) -> bool {
    state.is_in_tag(BURROW_SPOT_BLOCKS)
}

pub fn voice(voice: Voice) -> Option<u32> {
    match voice {
        Voice::Hurt => Some(sound_id(HURT_SOUND)),
        Voice::Death => Some(sound_id(DEATH_SOUND)),
        _ => None,
    }
}

/// `playStepSound`: on the ground, or on anything but a liquid, at a pitch drawn from the crab's random.
pub fn step(entity: &mut Entity, state: BlockState, position: [f64; 3]) -> Option<Footstep> {
    if !entity.body.on_ground && state.is_liquid_block() {
        return None;
    }
    let pitch = 1.0 + entity.random.next_float() * STEP_PITCH_SPREAD;
    Some(Footstep { sound: sound_id(STEP_SOUND).into(), volume: STEP_VOLUME, pitch, position })
}

fn crab_mut(entity: &mut Entity) -> Option<&mut Crab> {
    match &mut entity.behavior {
        Behavior::Mob(mob) => match &mut mob.kind {
            super::super::MobKind::Fnf(fnf) => fnf.crab_mut(),
            _ => None,
        },
        _ => None,
    }
}

pub fn is_crab(entity: &Entity) -> bool {
    matches!(&entity.behavior, Behavior::Mob(mob) if matches!(&mob.kind, super::super::MobKind::Fnf(fnf) if fnf.is_crab()))
}

impl Crab {
    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        put("Size", Tag::String(SIZES[size(data)].0.to_owned()));
        put("HasEgg", Tag::Byte(i8::from(has_egg(data))));
        let mut home = Compound::new();
        for (axis, name) in ["x", "y", "z"].into_iter().enumerate() {
            home.insert(name.to_owned(), Tag::Double(self.state.home[axis]));
        }
        put("Home", Tag::Compound(home));
    }

    /// `readAdditionalSaveData`, after the position: a crab saved without a home makes its place its home.
    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData, position: [f64; 3]) {
        let name = tag.string("Size").unwrap_or(SIZES[DEFAULT_SIZE].0);
        if let Some(size) = SIZES.iter().position(|(size, _)| *size == name) {
            set_size(data, size);
        }
        data.set(slot(HAS_EGG), EntityValue::Bool(tag.boolean("HasEgg").unwrap_or(false)));
        let home = tag.compound("Home").and_then(|home| Some([home.double("x")?, home.double("y")?, home.double("z")?]));
        self.state.home = home.unwrap_or(position);
    }
}

/// The crab's part of `finalizeSpawn`, after the rest: its place becomes its home, it takes a size from the level's
/// random, and waits 20 to 40 seconds, by its own random, before it may first wave.
pub fn finalize_spawn(entity: &mut Entity, random: &mut impl RandomSource) {
    let position = entity.body.position;
    let size = random.next_int_bounded(SIZES.len() as i32) as usize;
    set_size(&mut entity.data, size);
    let (slot, pose) = pose_value(Pose::Idle);
    entity.data.set(slot, pose);
    let cooldown = entity.random.next_int_between_inclusive(WAVE_COOLDOWN.0, WAVE_COOLDOWN.1);
    let Behavior::Mob(mob) = &mut entity.behavior else {
        return;
    };
    if let super::super::MobKind::Fnf(fnf) = &mut mob.kind
        && let Some(crab) = fnf.crab_mut()
    {
        crab.state.home = position;
    }
    if let Some(thinker) = mob.thinker.as_mut() {
        thinker.mind.memories.set(WAVE_COOLDOWN_MEMORY, cooldown);
    }
}

/// `CrabEggBlock.randomTick` gives a hatched crab its place as its home, as `getNewHome` does.
pub fn settle_home(entity: &mut Entity) {
    let position = entity.body.position;
    if let Some(crab) = crab_mut(entity) {
        crab.state.home = position;
    }
}

pub fn wave_cooldown(random: &mut impl RandomSource) -> i32 {
    random.next_int_between_inclusive(WAVE_COOLDOWN.0, WAVE_COOLDOWN.1)
}

/// `CrabEntity.tick`, before the entity's own: against a wall it climbs, and once climbing it falls slowly and steps
/// every six ticks. Its look control rests while it climbs.
pub fn tick_start(entity: &mut Entity, block: impl Fn([i32; 3]) -> BlockState, effects: &mut Vec<Effect>) {
    if !is_crab(entity) {
        return;
    }
    if !crate::modded::friendsandfoes::config::config().enable_crab {
        effects.push(Effect::Discard);
    }
    let collided = entity.body.horizontal_collision();
    entity.data.set(slot(CLIMBING_WALL), EntityValue::Bool(collided));
    let climbing = climbing_wall(&entity.data);
    let here = entity.body.block_position();
    let inside = block(here);
    let on_ground = entity.body.on_ground;
    let moving_fast = entity.body.delta.iter().map(|axis| axis * axis).sum::<f64>() >= MOVING;
    let Some(crab) = crab_mut(entity) else {
        return;
    };
    if climbing {
        crab.state.climbing_ticks += 1;
    } else {
        crab.state.climbing_ticks = 0;
    }
    let ticks = crab.state.climbing_ticks;
    let climbable = ticks > CLIMB_AFTER && climbing;
    if climbing && (on_ground || climbable) && moving_fast && !inside.is_liquid_block() && ticks % CLIMBING_STEP_EVERY == 0 {
        let position = entity.body.position;
        if let Some(step) = step(entity, inside, position)
            && !entity.data.boolean(SILENT)
        {
            effects.push(Effect::Sound(step, crate::game::sounds::NEUTRAL));
        }
    }
    if climbable {
        entity.body.delta[1] *= CLIMBING_FALL;
    }
    if let Behavior::Mob(mob) = &mut entity.behavior {
        mob.controls.look_paused = climbable;
    }
}

/// The crab part of `aiStep`: a dancing crab whose jukebox stopped, is gone or is out of earshot stops dancing, checked
/// every second.
pub fn ai_step(entity: &mut Entity, block: impl Fn([i32; 3]) -> BlockState) {
    if !is_crab(entity) || !dancing(&entity.data) || entity.tick_count % DANCE_CHECK_EVERY != 0 {
        return;
    }
    let position = entity.body.position;
    let Some(crab) = crab_mut(entity) else {
        return;
    };
    let radius = f64::from(calcite_data::GameEvent::named(JUKEBOX_PLAY).notification_radius());
    let stop = match crab.state.jukebox {
        None => true,
        Some(jukebox) => {
            let distance: f64 = (0..3).map(|axis| (f64::from(jukebox[axis]) + 0.5 - position[axis]).powi(2)).sum();
            distance >= radius * radius || block(jukebox).block().name() != JUKEBOX
        }
    };
    if stop {
        crab.state.jukebox = None;
        entity.data.set(slot(DANCING), EntityValue::Bool(false));
    }
}

/// `setJukeboxPlaying`, from the crab's jukebox listener.
pub fn set_jukebox_playing(entity: &mut Entity, jukebox: [i32; 3], playing: bool) {
    let was_dancing = dancing(&entity.data);
    let Some(crab) = crab_mut(entity) else {
        return;
    };
    if playing {
        if !was_dancing {
            crab.state.jukebox = Some(jukebox);
            entity.data.set(slot(DANCING), EntityValue::Bool(true));
        }
    } else if crab.state.jukebox.is_none_or(|current| current == jukebox) {
        crab.state.jukebox = None;
        entity.data.set(slot(DANCING), EntityValue::Bool(false));
    }
}

/// `ageBoundaryReached`: a crab grown up sheds a claw, if mobs drop loot.
pub fn grew_up(entity: &Entity) -> Option<Effect> {
    let items = calcite_data::registry("minecraft:item")?;
    let claw = items.id_of(CLAW)? as u32;
    let [x, y, z] = entity.body.position;
    Some(Effect::DropWhenMobDrops(calcite_items::ItemStack::new(claw, 1, Default::default()), [x, y + CLAW_DROP_HEIGHT, z]))
}
