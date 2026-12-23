//! Friends & Foes' iceologer (`IceologerEntity`): a spellcasting illager of snowy biomes. It keeps away from players
//! (and iron golems, if the config says), conjures ice chunks over its target and freezes it, and joins raids and
//! patrols.

use calcite_ai::{
    AvoidEntityGoal, FloatGoal, HurtByTargetGoal, LookAtMobGoal, LookAtPlayerGoal, NearestAttackableTargetGoal, Prey, RandomStrollGoal, Spell,
    SpellcasterCastingSpellGoal, SpellcasterUseSpellGoal, Threats,
};

use super::super::MobState;
use super::super::voice::{Voice, sound_id};
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;

pub const ICEOLOGER: &str = "friendsandfoes:iceologer";
pub const ICEOLOGER_CLASS: &str = "IceologerEntity";
pub const EXPERIENCE: i32 = 10;
const AMBIENT: &str = "friendsandfoes:entity.iceologer.ambient";
const HURT: &str = "friendsandfoes:entity.iceologer.hurt";
const DEATH: &str = "friendsandfoes:entity.iceologer.death";
pub const CAST_SPELL: &str = "friendsandfoes:entity.iceologer.cast_spell";
pub const PREPARE_SUMMON: &str = "friendsandfoes:entity.iceologer.prepare_summon";
pub const PREPARE_SLOWNESS: &str = "friendsandfoes:entity.iceologer.prepare_slowness";
const RAIDER_CLASS: &str = "Raider";
const PLAYER: &[&str] = &["minecraft:player"];
const IRON_GOLEMS: &[&str] = &["minecraft:iron_golem"];
const VILLAGERS: &str = "AbstractVillager";
const GLOW_SQUIDS: &[&str] = &["minecraft:glow_squid"];
const UNSEEN_MEMORY: i32 = 300;
const AVOID_DISTANCE: f32 = 8.0;
const AVOID_WALK: f64 = 0.6;
const AVOID_SPRINT: f64 = 1.0;
const STROLL_SPEED: f64 = 0.6;
const PLAYER_LOOK: f32 = 3.0;
const PLAYER_LOOK_CHANCE: f32 = 1.0;
const MOB_LOOK: f32 = 8.0;
/// `SlowTargetGoal.performSpellCasting`.
pub const FROZEN_TICKS: i32 = 400;

pub fn voice(voice: Voice) -> Option<u32> {
    let name = match voice {
        Voice::Ambient => AMBIENT,
        Voice::Hurt => HURT,
        Voice::Death => DEATH,
        Voice::Step | Voice::Eat => return None,
    };
    Some(sound_id(name))
}

/// `getCelebrateSound`: its ambient sound.
pub fn celebrate_sound() -> u32 {
    sound_id(AMBIENT)
}

pub fn prepare_sound(spell: Spell) -> Option<&'static str> {
    match spell {
        Spell::IceChunk => Some(PREPARE_SUMMON),
        Spell::Freeze => Some(PREPARE_SLOWNESS),
        _ => None,
    }
}

/// `registerGoals`, after a raider's own.
pub fn register_goals(mob: &mut MobState) {
    mob.navigation.path.set_can_float(true);
    let flee_golems = crate::modded::friendsandfoes::config::config().flee_away_from_iron_golems;
    let goals = &mut mob.selectors.goals;
    goals.add_goal(0, Box::new(FloatGoal::new()));
    goals.add_goal(1, Box::new(SpellcasterCastingSpellGoal::illusioner()));
    goals.add_goal(2, Box::new(AvoidEntityGoal::new(Threats::Players, AVOID_DISTANCE, AVOID_WALK, AVOID_SPRINT)));
    if flee_golems {
        goals.add_goal(2, Box::new(AvoidEntityGoal::new(Threats::IronGolems, AVOID_DISTANCE, AVOID_WALK, AVOID_SPRINT)));
    }
    goals.add_goal(3, Box::new(SpellcasterUseSpellGoal::new(Spell::IceChunk)));
    goals.add_goal(4, Box::new(SpellcasterUseSpellGoal::new(Spell::Freeze)));
    goals.add_goal(5, Box::new(RandomStrollGoal::new(STROLL_SPEED)));
    goals.add_goal(6, Box::new(LookAtPlayerGoal::with(PLAYER_LOOK, PLAYER_LOOK_CHANCE, false)));
    goals.add_goal(7, Box::new(LookAtMobGoal::new(MOB_LOOK)));
    let targets = &mut mob.selectors.targets;
    targets.add_goal(1, Box::new(HurtByTargetGoal::alerting_others(&[]).ignoring_damage_from(&[RAIDER_CLASS])));
    targets.add_goal(2, Box::new(NearestAttackableTargetGoal::new(Prey::Kinds(PLAYER), true).remembering_unseen(UNSEEN_MEMORY)));
    targets.add_goal(3, Box::new(NearestAttackableTargetGoal::new(Prey::Kinds(IRON_GOLEMS), false).remembering_unseen(UNSEEN_MEMORY)));
    targets.add_goal(4, Box::new(NearestAttackableTargetGoal::new(Prey::Class(VILLAGERS), false).remembering_unseen(UNSEEN_MEMORY)));
    targets.add_goal(5, Box::new(NearestAttackableTargetGoal::new(Prey::Kinds(GLOW_SQUIDS), false).remembering_unseen(UNSEEN_MEMORY)));
}

pub fn is_iceologer(entity: &Entity) -> bool {
    super::super::raider::raider_of(entity).is_some_and(super::super::raider::Raider::iceologer)
}

/// `IceologerEntity.tick`, before the entity's own: an iceologer the config turns off goes.
pub fn tick_start(entity: &Entity, effects: &mut Vec<Effect>) {
    if is_iceologer(entity) && !crate::modded::friendsandfoes::config::config().enable_iceologer {
        effects.push(Effect::Discard);
    }
}
