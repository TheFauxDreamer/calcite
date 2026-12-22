//! Friends & Foes' glare (`GlareEntity`): a flying, tamable `Animal` of lush caves. Wild, it keeps away from monsters;
//! tamed with glow berries, it shows its owner dark spots where monsters could spawn, grumpy, making monsters near it
//! glow. It shakes glow berries off cave vines and picks them up to eat.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use calcite_ai::brain::{GlobalPos, Memory, MemoryKind};
use calcite_ai::{MoveStyle};
use calcite_data::{entity_data_layout, entity_type_id};
use calcite_nbt::{Compound, Tag};
use calcite_pathfinding::{NavigationKind, Path, PathType};
use calcite_protocol::play::EntityValue;
use calcite_random::{LegacyRandom, RandomSource};

use super::super::ageable::{Animal, in_item_tag};
use super::super::fauna::Pet;
use super::super::navigation::Navigation;
use super::super::interact::{Held, Interacted, Interactor, Swing};
use super::super::voice::{Voice, sound_id};
use super::super::{MobKind, MobState};
use crate::game::entities::data::{SILENT, SynchedData};
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::tick::Effect;
use crate::game::play::body::{Footstep, Physique, Place};
use crate::physics::Dimensions;

pub const GLARE: &str = "friendsandfoes:glare";
const OWNER: &str = "GlareEntity";
const FLAGS: &str = "GLARE_FLAGS";
const GRUMPY: u8 = 2;
const TEMPT_ITEMS: &str = "friendsandfoes:glare_tempt_items";
pub const FOOD_ITEMS: &str = "friendsandfoes:glare_food_items";
pub const GLOW_BERRIES: &str = "minecraft:glow_berries";
const AMBIENT_SOUND: &str = "friendsandfoes:entity.glare.ambient";
const HURT_SOUND: &str = "friendsandfoes:entity.glare.hurt";
const DEATH_SOUND: &str = "friendsandfoes:entity.glare.death";
pub const EAT_SOUND: &str = "friendsandfoes:entity.glare.eat";
pub const GRUMPINESS_SOUND: &str = "friendsandfoes:entity.glare.grumpiness";
pub const RUSTLE_SOUND: &str = "friendsandfoes:entity.glare.rustle";
/// `playAmbientSound` and `playGrumpinessSound`: F&F's unseeded pitches.
pub const AMBIENT_VOLUME: f32 = 0.025;
pub const AMBIENT_PITCH: (f32, f32) = (0.85, 1.25);
pub const GRUMPY_VOLUME: f32 = 0.05;
pub const GRUMPY_PITCH: (f32, f32) = (1.2, 1.3);
pub const RUSTLE_VOLUME: f32 = 0.1;
pub const RUSTLE_PITCH: f32 = 0.1;
const HURT_PITCH: f32 = 0.5;
/// `getSpeed`, which ignores the move control's speed.
const SPEED: f32 = 0.1;
const BABY_SPEED: f32 = 0.05;
const ADULT_SCALE: f32 = 0.8;
const BABY_SCALE: f32 = 0.4;
const FLYING_MAX_TURN: i32 = 24;
const REQUIRED_PATH_LENGTH: f32 = 48.0;
/// `travel`: drags in water and lava, and the air's own.
const FLUID_SPEED: f32 = 0.02;
const WATER_DRAG: f64 = 0.8f32 as f64;
const LAVA_DRAG: f64 = 0.5;
const AIR_DRAG: f64 = 0.91f32 as f64;
/// `aiStep`: a point of health every ten ticks.
const HEAL_EVERY: i32 = 10;
/// `updateEyesPositionOffset`, whose look only the client shows; the server still draws for it.
const EYES_EVERY: i32 = 10;
/// `tryToTameWithGlowBerries`: one time in three.
const TAME_ONE_IN: i32 = 3;
const TAMED_HEALTH: f64 = 30.0;
const WILD_HEALTH: f64 = 10.0;
/// `GlareBrain`: cooldowns, in ticks.
pub const DARK_SPOT_COOLDOWN: (i32, i32) = (400, 800);
pub const GLOW_BERRIES_COOLDOWN: (i32, i32) = (600, 1200);
pub const ITEM_PICKUP_COOLDOWN: (i32, i32) = (20, 200);
pub const RETRY_COOLDOWN: (i32, i32) = (200, 400);

pub const DARK_SPOT: Memory<GlobalPos> = Memory::of(MemoryKind::GlareDarkSpotPos);
pub const GLOW_BERRIES_POS: Memory<GlobalPos> = Memory::of(MemoryKind::GlareGlowBerriesPos);
pub const IS_IDLE: Memory<bool> = Memory::of(MemoryKind::GlareIsIdle);
pub const IS_TAMED: Memory<bool> = Memory::of(MemoryKind::GlareIsTamed);
pub const DARK_SPOT_COOLDOWN_MEMORY: Memory<i32> = Memory::of(MemoryKind::GlareDarkSpotLocatingCooldown);
pub const GLOW_BERRIES_COOLDOWN_MEMORY: Memory<i32> = Memory::of(MemoryKind::GlareLocatingGlowBerriesCooldown);

#[derive(Default)]
pub struct Glare {
    pub animal: Animal,
    pub pet: Pet,
    pub state: GlareState,
}

/// What the glare keeps beyond its synched data, which its brain reads too.
#[derive(Default)]
pub struct GlareState {
    /// `CachedPathHolder`: the stroll's last path, as far along as the navigation took it, and how often it was reused.
    pub cached_path: Option<Path>,
    pub path_timer: i32,
    /// Whether its dimensions were ever refreshed, which only a change of its baby flag does for a glare: until then it
    /// keeps its type's own box, unscaled by `getAgeScale`, as Java computes dimensions only on a refresh.
    pub refreshed: bool,
}

/// The constructor: F&F's flying navigation and move control, kept out of fire, water, lava, cocoa and fences.
pub fn constructed(mob: &mut MobState) {
    mob.navigation = Navigation::of(NavigationKind::Flying, &mob.living);
    mob.navigation.path.set_can_open_doors(false);
    mob.navigation.path.set_can_float(false);
    let follow_range = mob.living.attributes.value(calcite_data::attribute_ids::FOLLOW_RANGE);
    mob.navigation.path.set_required_path_length_for(REQUIRED_PATH_LENGTH, follow_range);
    mob.controls.movement.style = MoveStyle::Flying { max_turn: FLYING_MAX_TURN, hovers_in_place: true };
    for (path_type, malus) in [
        (PathType::Fire, -1.0),
        (PathType::FireInNeighbor, -1.0),
        (PathType::Water, -1.0),
        (PathType::Lava, -1.0),
        (PathType::WaterBorder, 16.0),
        // F&F's `COCOA`, which is `AVOID_IN_AIR` in 26.4.
        (PathType::AvoidInAir, -1.0),
        (PathType::Fence, -1.0),
    ] {
        mob.navigation.malus.set(path_type, malus);
    }
    mob.can_pick_up_loot = true;
}

pub fn kind() -> Option<usize> {
    entity_type_id(GLARE)
}

fn slot(field: &str) -> u8 {
    static SLOTS: LazyLock<Mutex<HashMap<String, u8>>> = LazyLock::new(Default::default);
    let mut slots = SLOTS.lock().expect("the glare slot cache is never poisoned");
    *slots.entry(field.to_owned()).or_insert_with(|| {
        let kind = kind().expect("a glare exists where one is asked about");
        let position = entity_data_layout(kind).iter().position(|slot| slot.owner == OWNER && slot.field == field);
        position.unwrap_or_else(|| panic!("the glare has {field} in its entity data")) as u8
    })
}

pub fn flags_slot() -> u8 {
    slot(FLAGS)
}

pub fn grumpy_value(flags: u8, grumpy: bool) -> (u8, EntityValue) {
    let flags = if grumpy { flags | GRUMPY } else { flags & !GRUMPY };
    (slot(FLAGS), EntityValue::Byte(flags))
}

pub fn is_glare(entity: &Entity) -> bool {
    matches!(&entity.behavior, Behavior::Mob(mob) if matches!(&mob.kind, MobKind::Fnf(fnf) if fnf.is_glare()))
}

/// `getAgeScale`: smaller than its model, and smaller again as a baby; but only once its dimensions were refreshed.
pub fn dimensions(adult: Dimensions, baby: bool, refreshed: bool) -> Dimensions {
    if !baby && !refreshed {
        return adult;
    }
    adult.scaled(if baby { BABY_SCALE } else { ADULT_SCALE })
}

pub fn speed(baby: bool) -> f32 {
    if baby { BABY_SPEED } else { SPEED }
}

pub fn is_food(item: u32) -> bool {
    in_item_tag(item, TEMPT_ITEMS)
}

pub fn voice(voice: Voice) -> Option<u32> {
    match voice {
        Voice::Death => Some(sound_id(DEATH_SOUND)),
        _ => None,
    }
}

/// A pitch from F&F's own unseeded `java.util.Random`, which no server can match.
pub fn unseeded_pitch((low, high): (f32, f32)) -> f32 {
    let mut random = LegacyRandom::new(calcite_random::unique_seed());
    low + random.next_float() * (high - low)
}

pub fn sound_at(data: &SynchedData, position: [f64; 3], sound: &str, volume: f32, pitch: f32) -> Option<Effect> {
    if data.boolean(SILENT) {
        return None;
    }
    let step = Footstep { sound: sound_id(sound).into(), volume, pitch, position };
    Some(Effect::Sound(step, crate::game::sounds::NEUTRAL))
}

/// `playAmbientSound`: very quiet, at an unseeded pitch.
pub fn ambient_sound(data: &SynchedData, position: [f64; 3]) -> Option<Effect> {
    sound_at(data, position, AMBIENT_SOUND, AMBIENT_VOLUME, unseeded_pitch(AMBIENT_PITCH))
}

/// `playHurtSound`: low, and its hurt puts off the next ambient sound.
pub fn hurt_sound(data: &SynchedData, position: [f64; 3]) -> Option<Effect> {
    sound_at(data, position, HURT_SOUND, 1.0, HURT_PITCH)
}

impl Glare {
    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        self.pet.save(data, put);
    }

    /// `TamableAnimal.readAdditionalSaveData`: a glare loaded wild takes its taming side effects, which make its max
    /// health an attribute of its own, and so one sent to clients.
    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData, living: &mut super::super::living::Living) {
        if !self.pet.load(tag, data) {
            living.attributes.set_base(MAX_HEALTH, tamed_health(false));
        }
    }
}

/// The glare's part of `finalizeSpawn`, before the rest: waits before it may first look for a dark spot, glow berries,
/// or an item to pick up, all by its own random.
pub fn finalize_spawn(entity: &mut Entity) {
    let dark = entity.random.next_int_between_inclusive(DARK_SPOT_COOLDOWN.0, DARK_SPOT_COOLDOWN.1);
    let berries = entity.random.next_int_between_inclusive(GLOW_BERRIES_COOLDOWN.0, GLOW_BERRIES_COOLDOWN.1);
    let pickup = entity.random.next_int_between_inclusive(ITEM_PICKUP_COOLDOWN.0, ITEM_PICKUP_COOLDOWN.1);
    if let Behavior::Mob(mob) = &mut entity.behavior
        && let Some(thinker) = mob.thinker.as_mut()
    {
        thinker.mind.memories.set(DARK_SPOT_COOLDOWN_MEMORY, dark);
        thinker.mind.memories.set(GLOW_BERRIES_COOLDOWN_MEMORY, berries);
        thinker.mind.memories.set(calcite_ai::brain::keys::ITEM_PICKUP_COOLDOWN_TICKS, pickup);
    }
}

/// `GlareEntity.tick`, before the entity's own: gone if the config turns it off.
pub fn tick_start(entity: &mut Entity, effects: &mut Vec<Effect>) {
    if !is_glare(entity) {
        return;
    }
    if !crate::modded::friendsandfoes::config::config().enable_glare {
        effects.push(Effect::Discard);
    }
    let baby = super::super::state(entity).is_some_and(|mob| mob.baby());
    if baby && let Some(glare) = glare_mut(entity) {
        glare.state.refreshed = true;
    }
}

/// Java's holder keeps the very `Path` the navigation follows: while the navigation still follows it, the copy here
/// takes on how far along it went.
pub fn sync_cached_path(state: &mut GlareState, current: Option<&Path>) {
    let Some(cached) = state.cached_path.as_ref() else {
        return;
    };
    if let Some(current) = current.filter(|current| current.id() == cached.id()) {
        state.cached_path = Some(current.clone());
    }
}

/// The end of `GlareEntity.tick`: where its eyes look is the client's, but the server draws for it all the same.
pub fn tick_end(entity: &mut Entity) {
    if !is_glare(entity) || entity.tick_count % EYES_EVERY != 0 {
        return;
    }
    if entity.random.next_int_between_inclusive(0, 2) == 0 {
        entity.random.next_float();
        entity.random.next_float();
    }
}

/// `aiStep`, after the rest: alive and clear of walls, it heals a point every ten ticks.
pub fn ai_step(entity: &mut Entity, in_wall: bool) {
    if !is_glare(entity) || entity.tick_count % HEAL_EVERY != 0 || in_wall || super::super::living::health(&entity.data) <= 0.0 {
        return;
    }
    super::super::afflictions::heal(entity, 1.0);
}

/// `travel`: no gravity anywhere; slow in water and lava, at its own speed in the air.
pub fn travel(entity: &mut Entity, place: &Place, physique: &Physique, (input, speed): ([f32; 3], f32)) -> bool {
    if !is_glare(entity) {
        return false;
    }
    let (speed, drag) = if entity.in_water() {
        (FLUID_SPEED, WATER_DRAG)
    } else if entity.in_lava() {
        (FLUID_SPEED, LAVA_DRAG)
    } else {
        (speed, AIR_DRAG)
    };
    let body = &mut entity.body;
    body.move_relative(speed, input);
    let delta = body.delta;
    body.move_by(place, physique, delta);
    body.delta = body.delta.map(|axis| axis * drag);
    true
}

/// `applyTamingSideEffects`: a tamed glare has thirty health, and full.
pub fn tamed_health(tame: bool) -> f64 {
    if tame { TAMED_HEALTH } else { WILD_HEALTH }
}

fn glare_mut(entity: &mut Entity) -> Option<&mut Glare> {
    match &mut entity.behavior {
        Behavior::Mob(mob) => match &mut mob.kind {
            MobKind::Fnf(fnf) => fnf.glare_mut(),
            _ => None,
        },
        _ => None,
    }
}

const ENTITY_INTERACT: &str = "minecraft:entity_interact";
const MAX_HEALTH: usize = calcite_data::attribute_ids::MAX_HEALTH;

/// `gameEvent(ENTITY_INTERACT, this)`: F&F names the mob itself as the event's source. Calcite adds the player's own
/// after any interaction that swings, as `Mob.interact` does.
pub fn interact_event(entity: &Entity) -> Effect {
    let source = crate::game::entities::vibration_source(entity);
    Effect::GameEvent(calcite_data::GameEvent::named(ENTITY_INTERACT), entity.body.position, crate::world::game_events::Context::of(Some(source), None))
}

/// `mobInteract`, its own part: a wild glare given glow berries eats them, and one time in three is tamed.
pub fn interact(entity: &mut Entity, player: &Interactor) -> Option<Interacted> {
    if !is_glare(entity) || !super::super::interact::held_is(player.held, GLOW_BERRIES) || super::super::fauna::is_tame(&entity.data) {
        return None;
    }
    let mut effects: Vec<Effect> = sound_at(&entity.data, entity.body.position, EAT_SOUND, 1.0, 1.0).into_iter().collect();
    if entity.random.next_int_bounded(TAME_ONE_IN) == 0 {
        tame(entity, player.uuid);
        effects.push(Effect::FnfCriterion(player.uuid, Box::new(super::FnfCriterion::TameGlare)));
        effects.push(Effect::ToTrackers(calcite_protocol::play::entity_event(entity.id, super::super::fauna::taming_event(true))));
    } else {
        effects.push(Effect::ToTrackers(calcite_protocol::play::entity_event(entity.id, super::super::fauna::taming_event(false))));
    }
    effects.push(interact_event(entity));
    Some(Interacted { swing: Some(Swing::Predicted), held: Held::Consumed, effects })
}

/// `tame`: tame, owned, at thirty health. F&F fires its own criterion, not vanilla's.
fn tame(entity: &mut Entity, owner: u128) {
    super::super::fauna::set_tame_flag(&mut entity.data, true);
    super::super::fauna::set_pet_owner(&mut entity.data, Some(owner));
    let Entity { data, behavior, .. } = entity;
    if let Behavior::Mob(mob) = behavior {
        mob.living.attributes.set_base(MAX_HEALTH, tamed_health(true));
        let max = mob.living.attributes.value(MAX_HEALTH) as f32;
        super::super::living::set_health(data, &mob.living, max);
    }
}

/// The end of `mobInteract`: its owner, when nothing else came of it, makes it sit or stand; sitting, it stops at once.
pub fn sit_toggle(entity: &mut Entity, player: &Interactor) -> Option<Interacted> {
    if !is_glare(entity) || super::super::fauna::pet_owner(&entity.data) != Some(player.uuid) {
        return None;
    }
    let glare = glare_mut(entity)?;
    let sitting = !glare.pet.ordered_to_sit;
    glare.pet.ordered_to_sit = sitting;
    super::super::fauna::set_in_sitting_pose(&mut entity.data, sitting);
    let effects = if sitting { vec![Effect::FnfStopMovement] } else { Vec::new() };
    Some(Interacted { swing: Some(Swing::Predicted), held: Held::Kept, effects })
}

/// `hurtServer`, before the rest: a hurt glare gets up, and its navigation stops.
pub fn hurt_prelude(entity: &mut Entity) {
    let Some(glare) = glare_mut(entity) else {
        return;
    };
    glare.pet.ordered_to_sit = false;
    super::super::fauna::set_in_sitting_pose(&mut entity.data, false);
    if let Behavior::Mob(mob) = &mut entity.behavior {
        mob.navigation.path.set_speed_modifier(0.0);
        mob.navigation.path.stop();
    }
}

/// `jumpInLiquid`: it rises only a little.
pub const LIQUID_RISE: f64 = 0.01;

/// `canPickUpLoot`, which the glare works out rather than keeps: not while its pickup cools down, nor while it holds
/// something. Its save writes this, whatever `CanPickUpLoot` it was loaded with.
pub fn can_pick_up_loot(mob: &MobState) -> bool {
    !mob.thinker.as_deref().is_some_and(|thinker| thinker.mind.memories.has(MemoryKind::ItemPickupCooldownTicks))
        && mob.equipment.get(calcite_items::EquipmentSlot::MainHand).is_none()
}

/// `wantsToPickUp` and `pickUpItem`: with nothing in hand and no pickup cooldown, it takes a glow berry from a stack
/// within a block of it, leaving the rest where it was, heals by twice its nutrition, and waits again.
pub fn pick_up(entity: &mut Entity, store: &crate::game::entities::Entities, mob_griefing: bool, effects: &mut Vec<Effect>) {
    if !mob_griefing || super::super::living::health(&entity.data) <= 0.0 {
        return;
    }
    let cooling = match &entity.behavior {
        Behavior::Mob(mob) => !can_pick_up_loot(mob) || mob.combat.dead,
        _ => true,
    };
    if cooling {
        return;
    }
    let area = entity.bounding_box().inflate([1.0; 3]);
    for id in store.search(&area) {
        let Some(item) = store.get(id) else {
            continue;
        };
        let Behavior::Item(state) = &item.behavior else {
            continue;
        };
        if item.removed || state.stack.is_empty() || state.pickup_delay > 0 {
            continue;
        }
        let stack = &state.stack;
        if !super::super::interact::held_is(stack, GLOW_BERRIES) || !in_item_tag(stack.item, FOOD_ITEMS) {
            continue;
        }
        let nutrition = stack.food().map_or(1.0, |food| food.nutrition as f32);
        let (eaten, rest) = (stack.copy_with_count(1), (stack.count > 1).then(|| stack.copy_with_count(stack.count - 1)));
        if let Some(rest) = rest {
            effects.push(Effect::GlareDropped(rest, entity.body.position));
        }
        super::super::afflictions::heal(entity, 2.0 * nutrition);
        effects.extend(sound_at(&entity.data, entity.body.position, EAT_SOUND, 1.0, 1.0));
        effects.extend(item_particles(entity, &eaten));
        let cooldown = entity.random.next_int_between_inclusive(ITEM_PICKUP_COOLDOWN.0, ITEM_PICKUP_COOLDOWN.1);
        if let Behavior::Mob(mob) = &mut entity.behavior
            && let Some(thinker) = mob.thinker.as_mut()
        {
            thinker.mind.memories.set(calcite_ai::brain::keys::ITEM_PICKUP_COOLDOWN_TICKS, cooldown);
        }
        effects.push(Effect::GlareAte(id));
        return;
    }
}

/// `ParticleSpawner.spawnParticles` of the item's particles, seven of them.
fn item_particles(entity: &mut Entity, stack: &calcite_items::ItemStack) -> Vec<Effect> {
    let size = entity.size();
    let (width, height) = (f64::from(size.width), f64::from(size.height));
    (0..7)
        .map(|_| {
            let [x, y, z] = entity.body.position;
            let random = &mut entity.random;
            let at = [x + width * (2.0 * random.next_double() - 1.0), y + height * random.next_double() + 0.5, z + width * (2.0 * random.next_double() - 1.0)];
            let spread = [random.next_gaussian() * 0.02, random.next_gaussian() * 0.02, random.next_gaussian() * 0.02].map(|axis| axis as f32);
            Effect::ItemParticles(Box::new(stack.clone()), at, spread, 0.1)
        })
        .collect()
}

/// `getBreedOffspring`: the young of a tamed glare is tamed too, by the same owner, at thirty health.
pub fn pass_on(child: &mut Entity, breeder: &Entity) {
    if !is_glare(child) || !super::super::fauna::is_tame(&breeder.data) {
        return;
    }
    let Some(owner) = super::super::fauna::pet_owner(&breeder.data) else {
        return;
    };
    tame(child, owner);
}
