mod gear;
mod raid;
mod illager;
mod illager_view;
mod patrol;
mod ravager;
mod fang_spell;
mod spell_view;
mod spellcaster;
mod view;
mod witch;
mod witch_throw;

use calcite_ai::{
    FloatGoal, HurtByTargetGoal, LongDistancePatrolGoal, ObtainRaidLeaderBannerGoal, RaiderCelebrationGoal, RaiderMoveThroughVillageGoal, LookAtPlayerGoal, NearestAttackableWitchTargetGoal, NearestHealableRaiderTargetGoal, PathfindToRaidGoal, Prey,
    RandomLookAroundGoal, RandomStrollGoal, RangedAttackGoal,
};
use calcite_nbt::{Compound, Tag};

use super::voice::{Voice, sound_id};
use super::{MobKind, MobState, state};
use crate::game::entities::Entities;
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use calcite_ai::PlayerGlimpse;
pub use patrol::{Patrol, finalize as finalize_raider, find_patrol_target, lead_patrol};
pub use view::{RaiderCtx, set_patrol_target};
pub use witch::{Witch, absorbed_by_witch, potion_stack};
pub use witch_throw::{PotionThrow, throw_potion};
pub use gear::{check as check_gear, is_ominous_banner};
pub use raid::{take_raid_banner, died as raider_died, hurt as raider_hurt, RaidBuffs, apply_raid_buffs, join_raid, make_raid_leader, raider_of, raider_of_mut, wear_raid_banner};
pub use illager::{Pillager, Vindicator, named as illager_named};
pub use illager_view::{crossbow_use_tick, illager_entity, illager_friend, is_evoker, is_illager};
pub use fang_spell::FangVolley;
pub use spell_view::VexSummons;
pub use spellcaster::ILLUSIONER_BOW_INTERVAL;
pub use ravager::{MAX_HEAD_Y_ROT as RAVAGER_MAX_HEAD_Y_ROT, ROAR_EVENT as RAVAGER_ROAR_EVENT, Ravager, ai_step as ravager_ai_step, blocked as ravager_blocked, busy as ravager_busy, is_ravager};

pub const WITCH: &str = "minecraft:witch";
pub const RAIDER_CLASS: &str = "Raider";
const WITCH_CLASS: &str = "Witch";
const PATROL_SPEED: f64 = 0.7;
const PATROL_LEADER_SPEED: f64 = 0.595;
const VILLAGE_SPEED: f64 = 1.05_f32 as f64;
const VILLAGE_POI_DISTANCE: i32 = 1;
const WITCH_ATTACK_SPEED: f64 = 1.0;
const WITCH_ATTACK_INTERVAL: i32 = 60;
const WITCH_ATTACK_RADIUS: f32 = 10.0;
const WITCH_STROLL_SPEED: f64 = 1.0;
const WITCH_LOOK_DISTANCE: f32 = 8.0;
const WITCH_PLAYER_INTERVAL: i32 = 10;

#[derive(Default)]
pub struct Raider {
    pub patrol: Patrol,
    pub wave: i32,
    pub can_join_raid: bool,
    pub raid: Option<i32>,
    pub raid_ended: bool,
    pub loaded_raid: Option<i32>,
    pub ticks_outside_raid: i32,
    pub class: RaiderClass,
}

const PILLAGER_MAX_CLUSTER_SIZE: i32 = 1;

pub enum RaiderClass {
    Witch(Witch),
    Pillager(Pillager),
    Vindicator(Vindicator),
    Evoker(spellcaster::Spellcaster),
    Illusioner(spellcaster::Spellcaster),
    Ravager(Ravager),
    /// Friends & Foes' iceologer.
    Iceologer(spellcaster::Spellcaster),
    /// Friends & Foes' own illusioner, with its illusions.
    FnfIllusioner(spellcaster::Spellcaster, super::friendsandfoes::illusioner::Illusion),
}

impl Default for RaiderClass {
    fn default() -> RaiderClass {
        RaiderClass::Witch(Witch::default())
    }
}

impl Raider {
    pub fn create(name: &str) -> Option<Raider> {
        let class = match name {
            WITCH => RaiderClass::Witch(Witch::default()),
            illager::PILLAGER => RaiderClass::Pillager(Pillager::default()),
            illager::VINDICATOR => RaiderClass::Vindicator(Vindicator::default()),
            spellcaster::EVOKER => RaiderClass::Evoker(spellcaster::Spellcaster::default()),
            spellcaster::ILLUSIONER => RaiderClass::Illusioner(spellcaster::Spellcaster::default()),
            ravager::RAVAGER => RaiderClass::Ravager(Ravager::default()),
            super::friendsandfoes::iceologer::ICEOLOGER => RaiderClass::Iceologer(spellcaster::Spellcaster::default()),
            super::friendsandfoes::illusioner::ILLUSIONER => RaiderClass::FnfIllusioner(spellcaster::Spellcaster::default(), Default::default()),
            _ => return None,
        };
        Some(Raider { class, ..Raider::default() })
    }

    pub fn max_cluster_size(&self) -> Option<i32> {
        matches!(self.class, RaiderClass::Pillager(_)).then_some(PILLAGER_MAX_CLUSTER_SIZE)
    }

    pub fn class_name(&self) -> &'static str {
        match self.class {
            RaiderClass::Witch(_) => WITCH_CLASS,
            RaiderClass::Pillager(_) => illager::PILLAGER_CLASS,
            RaiderClass::Vindicator(_) => illager::VINDICATOR_CLASS,
            RaiderClass::Evoker(_) => spellcaster::EVOKER_CLASS,
            RaiderClass::Illusioner(_) => spellcaster::ILLUSIONER_CLASS,
            RaiderClass::Ravager(_) => ravager::RAVAGER_CLASS,
            RaiderClass::Iceologer(_) => super::friendsandfoes::iceologer::ICEOLOGER_CLASS,
            RaiderClass::FnfIllusioner(..) => super::friendsandfoes::illusioner::ILLUSIONER_CLASS,
        }
    }

    pub fn can_be_leader(&self) -> bool {
        !matches!(self.class, RaiderClass::Witch(_) | RaiderClass::Ravager(_))
    }

    pub fn witch(&self) -> Option<&Witch> {
        match &self.class {
            RaiderClass::Witch(witch) => Some(witch),
            _ => None,
        }
    }

    pub fn witch_mut(&mut self) -> Option<&mut Witch> {
        match &mut self.class {
            RaiderClass::Witch(witch) => Some(witch),
            _ => None,
        }
    }

    pub fn experience(&self) -> i32 {
        match self.class {
            RaiderClass::Evoker(_) => spellcaster::EVOKER_EXPERIENCE,
            RaiderClass::Illusioner(_) => spellcaster::ILLUSIONER_EXPERIENCE,
            RaiderClass::Ravager(_) => ravager::EXPERIENCE,
            RaiderClass::Iceologer(_) => super::friendsandfoes::iceologer::EXPERIENCE,
            RaiderClass::FnfIllusioner(..) => super::friendsandfoes::illusioner::EXPERIENCE,
            RaiderClass::Witch(_) | RaiderClass::Pillager(_) | RaiderClass::Vindicator(_) => super::monster::EXPERIENCE,
        }
    }

    pub fn illusioner(&self) -> bool {
        matches!(self.class, RaiderClass::Illusioner(_))
    }

    pub fn iceologer(&self) -> bool {
        matches!(self.class, RaiderClass::Iceologer(_))
    }

    pub fn fnf_illusioner(&self) -> bool {
        matches!(self.class, RaiderClass::FnfIllusioner(..))
    }

    /// An illusioner, vanilla's or Friends & Foes', which shoot alike.
    pub fn bow_illusioner(&self) -> bool {
        matches!(self.class, RaiderClass::Illusioner(_) | RaiderClass::FnfIllusioner(..))
    }

    pub fn ravager(&self) -> Option<&Ravager> {
        ravager::ravager_of(self)
    }

    pub fn ravager_mut(&mut self) -> Option<&mut Ravager> {
        match &mut self.class {
            RaiderClass::Ravager(ravager) => Some(ravager),
            _ => None,
        }
    }

    pub fn step_sound(&self) -> crate::game::play::body::StepSound {
        match self.class {
            RaiderClass::Ravager(_) => ravager::step_sound(),
            _ => crate::game::play::body::StepSound::Block,
        }
    }

    pub fn celebrate_sound(&self) -> u32 {
        if self.iceologer() {
            return super::friendsandfoes::iceologer::celebrate_sound();
        }
        sound_id(match self.class {
            RaiderClass::Witch(_) => "minecraft:entity.witch.celebrate",
            RaiderClass::Pillager(_) => "minecraft:entity.pillager.celebrate",
            RaiderClass::Vindicator(_) => "minecraft:entity.vindicator.celebrate",
            RaiderClass::Evoker(_) => "minecraft:entity.evoker.celebrate",
            RaiderClass::Illusioner(_) | RaiderClass::FnfIllusioner(..) => "minecraft:entity.illusioner.ambient",
            RaiderClass::Ravager(_) => "minecraft:entity.ravager.celebrate",
            RaiderClass::Iceologer(_) => unreachable!("the iceologer's celebrate sound is its own"),
        })
    }

    pub fn pillager(&self) -> bool {
        matches!(self.class, RaiderClass::Pillager(_))
    }

    pub fn johnny(&self) -> bool {
        matches!(&self.class, RaiderClass::Vindicator(vindicator) if vindicator.johnny)
    }

    pub fn voice(&self, voice: Voice) -> Option<u32> {
        let name = match (&self.class, voice) {
            (RaiderClass::Witch(_), Voice::Ambient) => "minecraft:entity.witch.ambient",
            (RaiderClass::Witch(_), Voice::Hurt) => "minecraft:entity.witch.hurt",
            (RaiderClass::Witch(_), Voice::Death) => "minecraft:entity.witch.death",
            (RaiderClass::Pillager(_), Voice::Ambient) => "minecraft:entity.pillager.ambient",
            (RaiderClass::Pillager(_), Voice::Hurt) => "minecraft:entity.pillager.hurt",
            (RaiderClass::Pillager(_), Voice::Death) => "minecraft:entity.pillager.death",
            (RaiderClass::Vindicator(_), Voice::Ambient) => "minecraft:entity.vindicator.ambient",
            (RaiderClass::Vindicator(_), Voice::Hurt) => "minecraft:entity.vindicator.hurt",
            (RaiderClass::Vindicator(_), Voice::Death) => "minecraft:entity.vindicator.death",
            (RaiderClass::Evoker(_), voice) => return spellcaster::evoker_voice(voice),
            (RaiderClass::Illusioner(_) | RaiderClass::FnfIllusioner(..), voice) => return spellcaster::illusioner_voice(voice),
            (RaiderClass::Ravager(_), voice) => return ravager::voice(voice),
            (RaiderClass::Iceologer(_), voice) => return super::friendsandfoes::iceologer::voice(voice),
            _ => return None,
        };
        Some(sound_id(name))
    }

    pub fn save(&self, put: &mut impl FnMut(&str, Tag)) {
        self.patrol.save(put);
        put("Wave", Tag::Int(self.wave));
        put("CanJoinRaid", Tag::Byte(i8::from(self.can_join_raid)));
        if let Some(raid) = self.raid
            && !self.raid_ended
        {
            put("RaidId", Tag::Int(raid));
        }
        illager::save(&self.class, put);
    }

    pub fn load(&mut self, tag: &Compound, _data: &mut SynchedData) {
        self.patrol.load(tag);
        self.wave = tag.int("Wave").unwrap_or(0);
        self.can_join_raid = tag.boolean("CanJoinRaid").unwrap_or(false);
        self.loaded_raid = tag.int("RaidId");
        illager::load(&mut self.class, tag);
    }

    pub fn picks_up_after_load(&self) -> bool {
        illager::picks_up_after_load(&self.class)
    }
}

pub fn raider(mob: &MobState) -> Option<&Raider> {
    match &mob.kind {
        MobKind::Raider(raider) => Some(raider),
        _ => None,
    }
}

pub fn has_raid(raider: &Raider, block: [i32; 3], level: &crate::world::Level) -> bool {
    view::current_raid(raider, level).is_some() || level.raids.raid_at(block).is_some()
}

pub fn is_captain(raider: &Raider, mob: &MobState) -> bool {
    raider.patrol.leader && is_ominous_banner(mob.equipment.get(calcite_items::EquipmentSlot::Head))
}

pub fn refuses_pickup(entity: &Entity, stack: &calcite_items::ItemStack) -> bool {
    state(entity).and_then(raider).is_some_and(|raider| raider.pillager() && !calcite_data::item_interaction(stack.item).banner)
}

pub fn is_raider(entity: &Entity) -> bool {
    state(entity).is_some_and(|mob| raider(mob).is_some())
}

fn target_distance_sqr(entity: &Entity, (store, players): (&Entities, &[PlayerGlimpse])) -> Option<f64> {
    let target = state(entity)?.target?;
    let position = match players.iter().find(|player| player.glimpse.id == target) {
        Some(player) => player.glimpse.position,
        None => store.get(target)?.body.position,
    };
    let [x, y, z] = entity.body.position;
    let (xd, yd, zd) = (position[0] - x, position[1] - y, position[2] - z);
    Some(xd * xd + yd * yd + zd * zd)
}

pub fn ai_step_start(entity: &mut Entity, around: (&Entities, &[PlayerGlimpse]), level: &crate::world::Level, effects: &mut Vec<Effect>) {
    let Some(witch) = state(entity).and_then(raider).map(|raider| raider.witch().is_some()) else {
        return;
    };
    if witch {
        let drinker = witch::Drinker {
            eyes_in_water: entity.eye_in_water(),
            on_fire: entity.on_fire(),
            target_distance_sqr: target_distance_sqr(entity, around),
            game_time: level.game_time(),
        };
        witch::drink_step(entity, &drinker, effects);
    }
    raid::ai_step(entity, around, level, effects);
}

pub fn register_goals(mob: &mut MobState) {
    let Some(raider) = raider(mob) else {
        return;
    };
    let class = match raider.class {
        RaiderClass::Witch(_) => register_witch_goals,
        RaiderClass::Pillager(_) => illager::register_pillager_goals,
        RaiderClass::Vindicator(_) => illager::register_vindicator_goals,
        RaiderClass::Evoker(_) => spellcaster::register_evoker_goals,
        RaiderClass::Illusioner(_) => spellcaster::register_illusioner_goals,
        RaiderClass::Ravager(_) => ravager::register_goals,
        RaiderClass::Iceologer(_) => super::friendsandfoes::iceologer::register_goals,
        RaiderClass::FnfIllusioner(..) => super::friendsandfoes::illusioner::register_goals,
    };
    let goals = &mut mob.selectors.goals;
    goals.add_goal(4, Box::new(LongDistancePatrolGoal::new(PATROL_SPEED, PATROL_LEADER_SPEED)));
    goals.add_goal(1, Box::new(ObtainRaidLeaderBannerGoal::default()));
    goals.add_goal(3, Box::new(PathfindToRaidGoal::default()));
    goals.add_goal(4, Box::new(RaiderMoveThroughVillageGoal::new(VILLAGE_SPEED, VILLAGE_POI_DISTANCE)));
    goals.add_goal(5, Box::new(RaiderCelebrationGoal));
    class(mob);
}

fn register_witch_goals(mob: &mut MobState) {
    mob.navigation.path.set_can_float(true);
    let goals = &mut mob.selectors.goals;
    goals.add_goal(1, Box::new(FloatGoal::new()));
    goals.add_goal(2, Box::new(RangedAttackGoal::new(WITCH_ATTACK_SPEED, WITCH_ATTACK_INTERVAL, WITCH_ATTACK_RADIUS)));
    goals.add_goal(2, Box::new(RandomStrollGoal::water_avoiding(WITCH_STROLL_SPEED)));
    goals.add_goal(3, Box::new(LookAtPlayerGoal::new(WITCH_LOOK_DISTANCE)));
    goals.add_goal(3, Box::new(RandomLookAroundGoal::default()));
    let targets = &mut mob.selectors.targets;
    targets.add_goal(1, Box::new(HurtByTargetGoal::new().ignoring_damage_from(&[RAIDER_CLASS])));
    targets.add_goal(2, Box::new(NearestHealableRaiderTargetGoal::new(Prey::Class(RAIDER_CLASS), true, None).sparing(WITCH_CLASS)));
    targets.add_goal(3, Box::new(NearestAttackableWitchTargetGoal::new(Prey::Players, WITCH_PLAYER_INTERVAL, true, None)));
}

pub fn walk_target_value(level: &dyn crate::game::spawning::SpawnView, block: [i32; 3]) -> f32 {
    super::monster::walk_target_value(level, block)
}

pub fn pillager_walk_target_value(_level: &dyn crate::game::spawning::SpawnView, _block: [i32; 3]) -> f32 {
    0.0
}
