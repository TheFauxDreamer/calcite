//! Friends & Foes' illusioner (`IllusionerEntity`), which stands in for vanilla's: a spellcasting illager with a bow
//! that blinds its target. Hurt, it turns invisible and scatters illusions of itself in a ring nine blocks wide,
//! hiding at one point of the ring. An illusion shoots like it, vanishes at a living one's blow, and goes when its time
//! is up or its illusioner dies.

use calcite_data::effect_ids::INVISIBILITY;
use calcite_ai::{
    AvoidEntityGoal, FloatGoal, HurtByTargetGoal, LookAtMobGoal, LookAtPlayerGoal, NearestAttackableTargetGoal, Prey, RandomStrollGoal, RangedBowAttackGoal, Spell,
    SpellcasterCastingSpellGoal, SpellcasterUseSpellGoal, Threats,
};
use calcite_items::EquipmentSlot;
use calcite_nbt::{Compound, Tag};
use calcite_random::RandomSource;

use super::super::voice::sound_effect;
use super::super::{MobKind, MobState};
use crate::game::entities::entity::{Behavior, Entity};
use crate::game::entities::mob::raider::{Raider, RaiderClass};
use crate::game::entities::tick::Effect;
use crate::game::entities::{Entities, default_stack};
use crate::game::play::DamageSource;
use crate::game::play::EffectInstance;
use crate::game::random_teleport::{Destination, Hard, find_landing};
use crate::world::World;

pub const ILLUSIONER: &str = super::ILLUSIONER;
pub const ILLUSIONER_CLASS: &str = "IllusionerEntity";
pub const EXPERIENCE: i32 = 5;
const IS_ILLUSION: &str = "IsIllusion";
const WAS_ATTACKED: &str = "WasAttacked";
const TICKS_UNTIL_DESPAWN: &str = "TicksUntilDespawn";
const TICKS_UNTIL_CAN_CREATE_ILLUSIONS: &str = "TicksUntilCanCreateIllusions";
const MIRROR_MOVE: &str = "minecraft:entity.illusioner.mirror_move";
const CLOUD: &str = "minecraft:cloud";
const CLOUD_PARTICLES: usize = 16;
const BOW: &str = "minecraft:bow";
const RAIDER_CLASS: &str = "Raider";
const RAIDERS: &str = "minecraft:raiders";
const ILLAGER_FRIENDS: &str = "minecraft:illager_friends";
const MANNEQUINS: &[&str] = &["minecraft:mannequin"];
const PLAYER: &[&str] = &["minecraft:player"];
const VILLAGERS: &str = "AbstractVillager";
const IRON_GOLEMS: &[&str] = &["minecraft:iron_golem"];
const UNSEEN_MEMORY: i32 = 300;
const AVOID_DISTANCE: f32 = 8.0;
const GOLEM_AVOID_WALK: f64 = 0.6;
const GOLEM_AVOID_SPRINT: f64 = 1.0;
const CREAKING_AVOID_WALK: f64 = 1.0;
const CREAKING_AVOID_SPRINT: f64 = 1.2;
const BOW_SPEED: f64 = 0.5;
const BOW_RADIUS: f32 = 15.0;
const STROLL_SPEED: f64 = 0.6;
const PLAYER_LOOK: f32 = 3.0;
const PLAYER_LOOK_CHANCE: f32 = 1.0;
const MOB_LOOK: f32 = 8.0;
/// `IllusionerBlindnessSpellGoal.performSpellCasting`: half vanilla's.
pub const BLINDNESS_TICKS: i32 = 200;
/// `createIllusions`: the ring's radius.
const RING_RADIUS: i32 = 9;
/// `tryToTeleport`: it starts eight blocks down and tries sixteen heights upward.
const TELEPORT_DROP: i32 = 8;
const TELEPORT_TRIES: usize = 16;

/// What F&F's illusioner keeps beyond a spellcaster's.
#[derive(Default)]
pub struct Illusion {
    pub is_illusion: bool,
    pub was_attacked: bool,
    pub ticks_until_despawn: i32,
    pub ticks_until_can_create: i32,
    /// `illusioner`: the one that made this illusion, by entity id. No save keeps it.
    pub illusioner: Option<i32>,
}

impl Illusion {
    pub fn save(&self, put: &mut impl FnMut(&str, Tag)) {
        put(IS_ILLUSION, Tag::Byte(i8::from(self.is_illusion)));
        put(WAS_ATTACKED, Tag::Byte(i8::from(self.was_attacked)));
        put(TICKS_UNTIL_DESPAWN, Tag::Int(self.ticks_until_despawn));
        put(TICKS_UNTIL_CAN_CREATE_ILLUSIONS, Tag::Int(self.ticks_until_can_create));
    }

    pub fn load(&mut self, tag: &Compound) {
        self.is_illusion = tag.boolean(IS_ILLUSION).unwrap_or(false);
        self.was_attacked = tag.boolean(WAS_ATTACKED).unwrap_or(false);
        self.ticks_until_despawn = tag.int(TICKS_UNTIL_DESPAWN).unwrap_or(0);
        self.ticks_until_can_create = tag.int(TICKS_UNTIL_CAN_CREATE_ILLUSIONS).unwrap_or(0);
    }
}

/// One illusion `createIllusions` makes, which the game makes after the illusioner's turn: at the ring's point, as
/// `tryToTeleport` finds it, from where the illusioner was then.
pub struct IllusionAt {
    pub illusioner: i32,
    pub max_health: f32,
    pub position: [f64; 3],
    pub rotation: [f32; 2],
    pub point: [i32; 3],
}

/// `registerGoals`, after a raider's own.
pub fn register_goals(mob: &mut MobState) {
    mob.navigation.path.set_can_float(true);
    let goals = &mut mob.selectors.goals;
    goals.add_goal(0, Box::new(FloatGoal::new()));
    goals.add_goal(1, Box::new(SpellcasterCastingSpellGoal::illusioner()));
    goals.add_goal(2, Box::new(AvoidEntityGoal::new(Threats::IronGolems, AVOID_DISTANCE, GOLEM_AVOID_WALK, GOLEM_AVOID_SPRINT)));
    goals.add_goal(3, Box::new(AvoidEntityGoal::new(Threats::Creakings, AVOID_DISTANCE, CREAKING_AVOID_WALK, CREAKING_AVOID_SPRINT)));
    goals.add_goal(5, Box::new(SpellcasterUseSpellGoal::new(Spell::Blindness)));
    goals.add_goal(6, Box::new(RangedBowAttackGoal::new(BOW_SPEED, BOW_RADIUS)));
    goals.add_goal(8, Box::new(RandomStrollGoal::new(STROLL_SPEED)));
    goals.add_goal(9, Box::new(LookAtPlayerGoal::with(PLAYER_LOOK, PLAYER_LOOK_CHANCE, false)));
    goals.add_goal(10, Box::new(LookAtMobGoal::new(MOB_LOOK)));
    let targets = &mut mob.selectors.targets;
    targets.add_goal(1, Box::new(HurtByTargetGoal::alerting_others(&[]).ignoring_damage_from(&[RAIDER_CLASS])));
    targets.add_goal(2, Box::new(NearestAttackableTargetGoal::new(Prey::Kinds(MANNEQUINS), true).remembering_unseen(UNSEEN_MEMORY)));
    targets.add_goal(3, Box::new(NearestAttackableTargetGoal::new(Prey::Kinds(PLAYER), true).remembering_unseen(UNSEEN_MEMORY)));
    targets.add_goal(4, Box::new(NearestAttackableTargetGoal::new(Prey::Class(VILLAGERS), false).remembering_unseen(UNSEEN_MEMORY)));
    targets.add_goal(4, Box::new(NearestAttackableTargetGoal::new(Prey::Kinds(IRON_GOLEMS), false).remembering_unseen(UNSEEN_MEMORY)));
}

fn illusion_mut(entity: &mut Entity) -> Option<&mut Illusion> {
    match &mut entity.behavior {
        Behavior::Mob(mob) => match &mut mob.kind {
            MobKind::Raider(raider) => match &mut raider.class {
                RaiderClass::FnfIllusioner(_, illusion) => Some(illusion),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    }
}

pub fn is_illusioner(entity: &Entity) -> bool {
    super::super::raider::raider_of(entity).is_some_and(Raider::fnf_illusioner)
}

/// `IllusionerEntity.tick`, before the entity's own: an illusioner the config turns off goes.
pub fn tick_start(entity: &Entity, effects: &mut Vec<Effect>) {
    if is_illusioner(entity) && !crate::modded::friendsandfoes::config::config().enable_illusioner {
        effects.push(Effect::Discard);
    }
}

/// `finalizeSpawn`: a bow in hand before the illager's own.
pub fn equip(mob: &mut MobState) {
    mob.equipment.set(EquipmentSlot::MainHand, default_stack(BOW));
}

fn lifetime() -> i32 {
    crate::modded::friendsandfoes::config::config().illusioner_illusion_lifetime_ticks
}

/// Where the game is, for an illusioner that teleports.
pub struct Ground<'a> {
    pub world: &'a World,
    pub level: usize,
    pub store: Option<&'a Entities>,
}

/// `aiStep`, after the mob's own: its cooldown runs down; once it is over, an illusioner that was attacked makes
/// illusions again; with no target, it calms. An illusion runs out, or goes with its illusioner.
pub fn ai_step(entity: &mut Entity, ground: &Ground, effects: &mut Vec<Effect>) {
    let has_target = super::super::state(entity).is_some_and(|mob| mob.target.is_some());
    let Some(illusion) = illusion_mut(entity) else {
        return;
    };
    if illusion.ticks_until_can_create > 0 {
        illusion.ticks_until_can_create -= 1;
    }
    if illusion.was_attacked && illusion.ticks_until_can_create == 0 {
        create_illusions(entity, ground, effects);
    }
    let Some(illusion) = illusion_mut(entity) else {
        return;
    };
    if illusion.was_attacked && !has_target && illusion.ticks_until_can_create < lifetime() / 3 {
        illusion.was_attacked = false;
        illusion.ticks_until_can_create = 0;
    }
    if !illusion.is_illusion {
        return;
    }
    if illusion.ticks_until_despawn > 0 {
        illusion.ticks_until_despawn -= 1;
    }
    let orphaned = illusion.illusioner.is_some_and(|id| ground.store.and_then(|store| store.get(id)).is_none_or(|illusioner| !super::super::tick::alive(illusioner)));
    if illusion.ticks_until_despawn == 0 || orphaned {
        discard_illusion(entity, effects);
    }
}

/// `hurtServer`, before the illager's own. Raiders and the illagers' friends can't hurt it; nor can anything but a
/// living one hurt an illusion, which a living one's blow makes vanish. An illusioner hurt by anyone else (but a
/// creative player) makes its illusions first, if it may.
pub fn hurt(entity: &mut Entity, source: &DamageSource, ground: &Ground, effects: &mut Vec<Effect>) -> Option<bool> {
    let illusion = illusion_mut(entity)?;
    let attacker = source.causing.as_ref();
    let tagged = |tag: &str| attacker.is_some_and(|attacker| super::super::in_entity_tag(attacker.kind, tag));
    if tagged(ILLAGER_FRIENDS) || tagged(RAIDERS) || illusion.is_illusion && !attacker.is_some_and(|attacker| attacker.living) {
        return Some(false);
    }
    let attacker = attacker?;
    if illusion.is_illusion {
        discard_illusion(entity, effects);
        return Some(false);
    }
    if illusion.ticks_until_can_create == 0 && !(attacker.player && attacker.creative) {
        create_illusions(entity, ground, effects);
    }
    None
}

/// `createIllusions`: a mirror sound, invisibility, a puff of cloud; then, around where it stood, it hides at one
/// point of the ring, drawn at random, and leaves an illusion at each other.
fn create_illusions(entity: &mut Entity, ground: &Ground, effects: &mut Vec<Effect>) {
    let config = crate::modded::friendsandfoes::config::config();
    if let Some(illusion) = illusion_mut(entity) {
        illusion.was_attacked = true;
        illusion.ticks_until_can_create = config.illusioner_illusion_lifetime_ticks;
    }
    mirror_sound(entity, effects);
    let invisibility = EffectInstance::new(INVISIBILITY, config.illusioner_invisibility_ticks, 0, false, true);
    effects.push(Effect::Afflict(entity.id, Box::new(invisibility)));
    effects.extend(cloud_particles(entity));
    let count = config.illusioner_max_illusions_count;
    if count == 0 {
        return;
    }
    let position = entity.body.position;
    let slice = std::f32::consts::TAU / count as f32;
    let hiding = entity.random.next_int_bounded(count);
    let max_health = super::super::state(entity).map_or(0.0, |mob| mob.living.max_health());
    for point in 0..count {
        let angle = slice * point as f32;
        let x = (position[0] + f64::from(RING_RADIUS as f32 * calcite_java::mth::cos(f64::from(angle)))) as i32;
        let y = position[1] as i32;
        let z = (position[2] + f64::from(RING_RADIUS as f32 * calcite_java::mth::sin(f64::from(angle)))) as i32;
        if point == hiding {
            try_to_teleport(entity, [x, y, z], ground, effects);
        } else {
            let at = IllusionAt { illusioner: entity.id, max_health, position: entity.body.position, rotation: entity.body.rotation, point: [x, y, z] };
            effects.push(Effect::Fnf(Box::new(super::FnfEffect::Illusion(at))));
        }
    }
}

/// `tryToTeleport`: from eight blocks below the point, up to sixteen heights upward, the first where
/// `randomTeleport` finds ground.
pub fn try_to_teleport(entity: &mut Entity, point: [i32; 3], ground: &Ground, effects: &mut Vec<Effect>) -> bool {
    try_to_teleport_among(entity, point, (ground.world, ground.level, Hard::of(ground.store)), effects)
}

/// `tryToTeleport`, against the given hard boxes, as a player's turn knows them.
pub fn try_to_teleport_among(entity: &mut Entity, [x, y, z]: [i32; 3], (world, level_index, hard): (&World, usize, Hard), effects: &mut Vec<Effect>) -> bool {
    let level = &world.levels[level_index];
    let mut y = y - TELEPORT_DROP;
    let bottom = f64::from(y.max(level.min_y()));
    let top = (bottom + 16.0).min(f64::from(level.dimension_type.logical_height - 1));
    if bottom > top {
        return false;
    }
    let destination = Destination { world, level: level_index, size: entity.size(), hard };
    for _ in 0..TELEPORT_TRIES {
        y = f64::from(y + 1).clamp(bottom, top) as i32;
        if let Some(landing) = find_landing(&destination, [f64::from(x), f64::from(y), f64::from(z)], |_| false) {
            teleport_to(entity, landing, effects);
            return true;
        }
    }
    false
}

/// `teleportTo`: there at once, rotation kept, riders along; a pathfinder stops its path.
fn teleport_to(entity: &mut Entity, landing: [f64; 3], effects: &mut Vec<Effect>) {
    let rotation = entity.body.rotation;
    entity.body.snap_to(landing, rotation);
    if let Behavior::Mob(mob) = &mut entity.behavior {
        mob.navigation.path.stop();
        mob.living.old_position = landing;
    }
    if !entity.passengers.is_empty() {
        effects.push(Effect::TeleportRiders);
    }
}

/// `createIllusion`, once the game has its entity: a bowman as hale as the illusioner, at its place, then at the
/// ring's point if it may stand there. Gives the particles it spawns with, if it does.
pub fn make_illusion(illusion: &mut Entity, at: &IllusionAt, ground: &Ground) -> Option<Vec<Effect>> {
    if let Behavior::Mob(mob) = &mut illusion.behavior {
        equip(mob);
    }
    let lifetime = lifetime();
    let state = illusion_mut(illusion)?;
    state.is_illusion = true;
    state.illusioner = Some(at.illusioner);
    state.ticks_until_despawn = lifetime;
    if let Behavior::Mob(mob) = &illusion.behavior {
        super::super::set_health(&mut illusion.data, &mob.living, at.max_health);
    }
    illusion.body.snap_to(at.position, at.rotation);
    let mut effects = Vec::new();
    if !try_to_teleport(illusion, at.point, ground, &mut effects) {
        return None;
    }
    effects.extend(cloud_particles(illusion));
    Some(effects)
}

/// `discardIllusion`.
fn discard_illusion(entity: &mut Entity, effects: &mut Vec<Effect>) {
    mirror_sound(entity, effects);
    effects.extend(cloud_particles(entity));
    effects.push(Effect::Discard);
}

fn mirror_sound(entity: &mut Entity, effects: &mut Vec<Effect>) {
    let Some(voicing) = super::super::state(entity).map(MobState::voicing) else {
        return;
    };
    effects.extend(sound_effect(&entity.data, &mut entity.random, entity.body.position, super::super::voice::sound_id(MIRROR_MOVE), &voicing));
}

/// `spawnCloudParticles`: sixteen single clouds over its body.
fn cloud_particles(entity: &mut Entity) -> Vec<Effect> {
    let size = entity.size();
    let (width, height) = (f64::from(size.width), f64::from(size.height));
    (0..CLOUD_PARTICLES)
        .map(|_| {
            let [x, y, z] = entity.body.position;
            let random = &mut entity.random;
            let px = x + width * (2.0 * random.next_double() - 1.0) * 0.5;
            let py = y + height * random.next_double() + 0.5;
            let pz = z + width * (2.0 * random.next_double() - 1.0) * 0.5;
            Effect::Particle(CLOUD, [px, py, pz])
        })
        .collect()
}
