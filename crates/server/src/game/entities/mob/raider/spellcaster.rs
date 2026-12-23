use calcite_ai::{
    AvoidEntityGoal, FloatGoal, HurtByTargetGoal, LookAtMobGoal, LookAtPlayerGoal, NearestAttackableTargetGoal, Prey, RandomStrollGoal, RangedBowAttackGoal, Spell,
    SpellcasterCastingSpellGoal, SpellcasterUseSpellGoal, Threats,
};
use calcite_items::EquipmentSlot;
use calcite_nbt::{Compound, Tag};

use super::super::MobState;
use super::super::voice::sound_id;
use super::RAIDER_CLASS;
use crate::game::entities::default_stack;

pub const EVOKER: &str = "minecraft:evoker";
pub const ILLUSIONER: &str = "minecraft:illusioner";
pub const EVOKER_CLASS: &str = "Evoker";
pub const ILLUSIONER_CLASS: &str = "Illusioner";
pub const EVOKER_EXPERIENCE: i32 = 10;
pub const ILLUSIONER_EXPERIENCE: i32 = 5;
const SPELL_TICKS: &str = "SpellTicks";
const BOW: &str = "minecraft:bow";
const PLAYER: &[&str] = &["minecraft:player"];
const VILLAGERS: &str = "AbstractVillager";
const IRON_GOLEMS: &[&str] = &["minecraft:iron_golem"];
const UNSEEN_MEMORY: i32 = 300;
const AVOID_DISTANCE: f32 = 8.0;
const EVOKER_AVOID_WALK: f64 = 0.6;
const EVOKER_AVOID_SPRINT: f64 = 1.0;
const ILLUSIONER_AVOID_WALK: f64 = 1.0;
const ILLUSIONER_AVOID_SPRINT: f64 = 1.2;
const STROLL_SPEED: f64 = 0.6;
const PLAYER_LOOK: f32 = 3.0;
const PLAYER_LOOK_CHANCE: f32 = 1.0;
const MOB_LOOK: f32 = 8.0;
const BOW_SPEED: f64 = 0.5;
const BOW_RADIUS: f32 = 15.0;
pub const ILLUSIONER_BOW_INTERVAL: i32 = 20;

#[derive(Default)]
pub struct Spellcaster {
    pub ticks: i32,
    pub spell: Spell,
    pub wololo: Option<i32>,
}

impl Spellcaster {
    pub fn save(&self, put: &mut impl FnMut(&str, Tag)) {
        put(SPELL_TICKS, Tag::Int(self.ticks));
    }

    pub fn load(&mut self, tag: &Compound) {
        self.ticks = tag.int(SPELL_TICKS).unwrap_or(0);
    }
}

pub fn evoker_voice(voice: super::super::voice::Voice) -> Option<u32> {
    use super::super::voice::Voice;
    let name = match voice {
        Voice::Ambient => "minecraft:entity.evoker.ambient",
        Voice::Hurt => "minecraft:entity.evoker.hurt",
        Voice::Death => "minecraft:entity.evoker.death",
        Voice::Step | Voice::Eat => return None,
    };
    Some(sound_id(name))
}

pub fn illusioner_voice(voice: super::super::voice::Voice) -> Option<u32> {
    use super::super::voice::Voice;
    let name = match voice {
        Voice::Ambient => "minecraft:entity.illusioner.ambient",
        Voice::Hurt => "minecraft:entity.illusioner.hurt",
        Voice::Death => "minecraft:entity.illusioner.death",
        Voice::Step | Voice::Eat => return None,
    };
    Some(sound_id(name))
}

pub fn prepare_sound(spell: Spell) -> Option<&'static str> {
    match spell {
        Spell::SummonVex => Some("minecraft:entity.evoker.prepare_summon"),
        Spell::Fangs => Some("minecraft:entity.evoker.prepare_attack"),
        Spell::Wololo => Some("minecraft:entity.evoker.prepare_wololo"),
        Spell::Disappear => Some("minecraft:entity.illusioner.prepare_mirror"),
        Spell::Blindness => Some("minecraft:entity.illusioner.prepare_blindness"),
        Spell::None | Spell::IceChunk | Spell::Freeze => None,
    }
}

pub fn cast_sound(evoker: bool) -> &'static str {
    if evoker { "minecraft:entity.evoker.cast_spell" } else { "minecraft:entity.illusioner.cast_spell" }
}

fn add_spellcaster_targets(mob: &mut MobState, golem_memory: bool) {
    let targets = &mut mob.selectors.targets;
    targets.add_goal(1, Box::new(HurtByTargetGoal::alerting_others(&[]).ignoring_damage_from(&[RAIDER_CLASS])));
    targets.add_goal(2, Box::new(NearestAttackableTargetGoal::new(Prey::Kinds(PLAYER), true).remembering_unseen(UNSEEN_MEMORY)));
    targets.add_goal(3, Box::new(NearestAttackableTargetGoal::new(Prey::Class(VILLAGERS), false).remembering_unseen(UNSEEN_MEMORY)));
    let golems = NearestAttackableTargetGoal::new(Prey::Kinds(IRON_GOLEMS), false);
    targets.add_goal(3, Box::new(if golem_memory { golems.remembering_unseen(UNSEEN_MEMORY) } else { golems }));
}

fn add_looks(mob: &mut MobState) {
    let goals = &mut mob.selectors.goals;
    goals.add_goal(8, Box::new(RandomStrollGoal::new(STROLL_SPEED)));
    goals.add_goal(9, Box::new(LookAtPlayerGoal::with(PLAYER_LOOK, PLAYER_LOOK_CHANCE, false)));
    goals.add_goal(10, Box::new(LookAtMobGoal::new(MOB_LOOK)));
}

pub fn register_evoker_goals(mob: &mut MobState) {
    mob.navigation.path.set_can_float(true);
    let goals = &mut mob.selectors.goals;
    goals.add_goal(0, Box::new(FloatGoal::new()));
    goals.add_goal(1, Box::new(SpellcasterCastingSpellGoal::evoker()));
    goals.add_goal(2, Box::new(AvoidEntityGoal::new(Threats::Players, AVOID_DISTANCE, EVOKER_AVOID_WALK, EVOKER_AVOID_SPRINT)));
    goals.add_goal(3, Box::new(AvoidEntityGoal::new(Threats::Creakings, AVOID_DISTANCE, EVOKER_AVOID_WALK, EVOKER_AVOID_SPRINT)));
    goals.add_goal(4, Box::new(SpellcasterUseSpellGoal::new(Spell::SummonVex)));
    goals.add_goal(5, Box::new(SpellcasterUseSpellGoal::new(Spell::Fangs)));
    goals.add_goal(6, Box::new(SpellcasterUseSpellGoal::new(Spell::Wololo)));
    add_looks(mob);
    add_spellcaster_targets(mob, false);
}

pub fn register_illusioner_goals(mob: &mut MobState) {
    mob.navigation.path.set_can_float(true);
    let goals = &mut mob.selectors.goals;
    goals.add_goal(0, Box::new(FloatGoal::new()));
    goals.add_goal(1, Box::new(SpellcasterCastingSpellGoal::illusioner()));
    goals.add_goal(3, Box::new(AvoidEntityGoal::new(Threats::Creakings, AVOID_DISTANCE, ILLUSIONER_AVOID_WALK, ILLUSIONER_AVOID_SPRINT)));
    goals.add_goal(4, Box::new(SpellcasterUseSpellGoal::new(Spell::Disappear)));
    goals.add_goal(5, Box::new(SpellcasterUseSpellGoal::new(Spell::Blindness)));
    goals.add_goal(6, Box::new(RangedBowAttackGoal::new(BOW_SPEED, BOW_RADIUS)));
    add_looks(mob);
    add_spellcaster_targets(mob, true);
}

pub fn equip_illusioner(mob: &mut MobState) {
    mob.equipment.set(EquipmentSlot::MainHand, default_stack(BOW));
}
