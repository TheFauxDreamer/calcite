//! Better End's mobs that aren't a kind of vanilla's own, behind one arm of `MobKind`: Calcite's files dispatch here with
//! a line each. The end slime is a cube (`hostile::cube`), the end fish and the cubozoa are fish (`aquatic::fish`).

mod drops;
mod flying;

use calcite_ai::{LookAtPlayerGoal, MeleeAttackGoal, NearestAttackableTargetGoal, Prey, RandomLookAroundGoal, RandomStrollGoal};
use calcite_data::effect_ids::BLINDNESS;
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;
use calcite_random::{LegacyRandom, RandomSource};

use super::ageable::Animal;
use super::aquatic::{Aquatic, FishKind};
use super::voice::{Voice, Voicing, sound_effect, sound_id};
use super::zombie::Hit;
use super::{MobKind, MobState, state};
use crate::game::entities::data::{CUSTOM_NAME, SILENT, SynchedData};
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::play::body::{Footstep, StepSound};
use crate::game::spawning::SpawnView;
use crate::world::Level;
use calcite_data::SoundEvent;
pub use drops::{Slain, drop_loot};
pub use flying::{Hive, SILK_MOTH, SilkMoth};

pub const SHADOW_WALKER: &str = "betterend:shadow_walker";
pub const DRAGONFLY: &str = "betterend:dragonfly";
const HURT_SOUND: &str = "minecraft:entity.generic.hurt";
const DEATH_SOUND: &str = "minecraft:entity.generic.death";
/// `MHelper.randRange` for the volume of what a dragonfly or a shadow walker utters, and the latter's pitch.
const QUIETEST: f32 = 0.25;
const LOUDEST: f32 = 0.5;
const LOWEST: f32 = 0.75;
const HIGHEST: f32 = 1.25;
const BLINDNESS_TICKS: i32 = 60;
const SPEED: f64 = 1.0;
const LOOK_DISTANCE: f32 = 8.0;
/// The gaussians each tick's particles draw, and how rarely an end fish bubbles.
const WALKER_GAUSSIANS: usize = 9;
const BUBBLE_GAUSSIANS: usize = 3;
const BUBBLE_ONE_IN: i32 = 8;
const WATER: &str = "minecraft:water";

pub enum BetterEnd {
    ShadowWalker,
    Dragonfly(Animal),
    SilkMoth(Box<SilkMoth>),
}

fn own(entity: &Entity) -> Option<&BetterEnd> {
    match &state(entity)?.kind {
        MobKind::BetterEnd(own) => Some(own),
        _ => None,
    }
}

/// Whether the mob is a dragonfly or a silk moth, which have no weight and take no harm from a fall.
pub fn flies(entity: &Entity) -> bool {
    own(entity).is_some_and(|own| own.animal().is_some())
}

fn rand_range(random: &mut impl RandomSource, min: f32, max: f32) -> f32 {
    min + random.next_float() * (max - min)
}

impl BetterEnd {
    pub fn of_type(name: &str) -> Option<BetterEnd> {
        Some(match name {
            SHADOW_WALKER => BetterEnd::ShadowWalker,
            DRAGONFLY => BetterEnd::Dragonfly(Animal::default()),
            SILK_MOTH => BetterEnd::SilkMoth(Box::default()),
            _ => return None,
        })
    }

    pub fn constructed(mob: &mut MobState) {
        let MobKind::BetterEnd(own) = &mob.kind else {
            return;
        };
        match own {
            BetterEnd::ShadowWalker => register_walker_goals(mob),
            BetterEnd::Dragonfly(_) => flying::dragonfly_constructed(mob),
            BetterEnd::SilkMoth(_) => flying::silk_moth_constructed(mob),
        }
    }

    pub fn animal(&self) -> Option<&Animal> {
        match self {
            BetterEnd::ShadowWalker => None,
            BetterEnd::Dragonfly(animal) => Some(animal),
            BetterEnd::SilkMoth(moth) => Some(&moth.animal),
        }
    }

    pub fn animal_mut(&mut self) -> Option<&mut Animal> {
        match self {
            BetterEnd::ShadowWalker => None,
            BetterEnd::Dragonfly(animal) => Some(animal),
            BetterEnd::SilkMoth(moth) => Some(&mut moth.animal),
        }
    }

    pub fn class_name(&self) -> &'static str {
        match self {
            BetterEnd::ShadowWalker => "ShadowWalkerEntity",
            BetterEnd::Dragonfly(_) => "DragonflyEntity",
            BetterEnd::SilkMoth(_) => "SilkMothEntity",
        }
    }

    pub fn pushable(&self) -> Option<bool> {
        match self {
            BetterEnd::ShadowWalker => None,
            BetterEnd::Dragonfly(_) => Some(false),
            BetterEnd::SilkMoth(_) => Some(true),
        }
    }

    /// A dragonfly is a `DespawnableAnimal`, which stays only with a name.
    pub fn remove_when_far_away(&self, data: &SynchedData) -> bool {
        match self {
            BetterEnd::ShadowWalker => true,
            BetterEnd::Dragonfly(_) => !matches!(data.get(CUSTOM_NAME), EntityValue::Name(Some(_))),
            BetterEnd::SilkMoth(_) => false,
        }
    }

    pub fn food_rule(&self) -> fn(u32) -> bool {
        match self {
            BetterEnd::SilkMoth(_) => flying::silk_moth_eats,
            _ => |_| false,
        }
    }

    pub fn walk_target(&self) -> fn(&dyn SpawnView, [i32; 3]) -> f32 {
        match self {
            BetterEnd::ShadowWalker => super::monster::walk_target_value,
            BetterEnd::Dragonfly(_) => super::fauna::bee_walk_target_value,
            BetterEnd::SilkMoth(_) => super::ageable::walk_target_value,
        }
    }

    pub fn voice(&self, voice: Voice) -> Option<u32> {
        let name = match (self, voice) {
            (_, Voice::Eat | Voice::Step) | (BetterEnd::SilkMoth(_), Voice::Ambient) => return None,
            (BetterEnd::ShadowWalker, Voice::Ambient) => "betterend:betterend.entity.shadow_walker",
            (BetterEnd::ShadowWalker, Voice::Hurt) => "betterend:betterend.entity.shadow_walker_damage",
            (BetterEnd::ShadowWalker, Voice::Death) => "betterend:betterend.entity.shadow_walker_death",
            (BetterEnd::Dragonfly(_), Voice::Ambient) => "betterend:betterend.entity.dragonfly",
            (_, Voice::Hurt) => HURT_SOUND,
            (_, Voice::Death) => DEATH_SOUND,
        };
        Some(sound_id(name))
    }

    pub fn step_sound(&self) -> StepSound {
        match self {
            BetterEnd::ShadowWalker => StepSound::Silent,
            _ => StepSound::Block,
        }
    }

    /// `playSound(sound, getSoundVolume(), getVoicePitch())`, which draws the volume first where it isn't fixed.
    pub fn speak(&self, (data, random): (&SynchedData, &mut LegacyRandom), position: [f64; 3], sound: SoundEvent, voicing: &Voicing) -> Option<Effect> {
        let volume = match self {
            BetterEnd::SilkMoth(_) => voicing.volume,
            _ => rand_range(random, QUIETEST, LOUDEST),
        };
        if let BetterEnd::ShadowWalker = self {
            let pitch = rand_range(random, LOWEST, HIGHEST);
            let step = Footstep { sound, volume, pitch, position };
            return (!data.boolean(SILENT)).then_some(Effect::Sound(step, voicing.source));
        }
        sound_effect(data, random, position, sound, &Voicing { volume, ..*voicing })
    }

    pub fn on_hit(&self) -> Hit {
        match self {
            BetterEnd::ShadowWalker => Hit { inflicted: Some((BLINDNESS, BLINDNESS_TICKS)), only_anew: true, ..Hit::default() },
            _ => Hit::default(),
        }
    }

    pub fn save(&self, put: &mut impl FnMut(&str, Tag)) {
        if let BetterEnd::SilkMoth(moth) = self {
            moth.save(put);
        }
    }

    pub fn load(&mut self, tag: &Compound) {
        if let BetterEnd::SilkMoth(moth) = self {
            moth.load(tag);
        }
    }
}

fn register_walker_goals(mob: &mut MobState) {
    let goals = &mut mob.selectors.goals;
    goals.add_goal(2, Box::new(MeleeAttackGoal::zombie(SPEED, false)));
    goals.add_goal(7, Box::new(RandomStrollGoal::water_avoiding(SPEED)));
    goals.add_goal(8, Box::new(LookAtPlayerGoal::new(LOOK_DISTANCE)));
    goals.add_goal(8, Box::new(RandomLookAroundGoal::default()));
    mob.selectors.targets.add_goal(2, Box::new(NearestAttackableTargetGoal::new(Prey::Players, true)));
}

/// What the mobs draw at the end of a tick for particles only their clients would see.
pub fn tick_end(entity: &mut Entity, level: &Level) {
    let Some(mob) = state(entity) else {
        return;
    };
    let gaussians = match &mob.kind {
        MobKind::BetterEnd(BetterEnd::ShadowWalker) => WALKER_GAUSSIANS,
        MobKind::Aquatic(Aquatic::Fish(fish)) if fish.kind == FishKind::EndFish => {
            let bubbles = entity.random.next_int_bounded(BUBBLE_ONE_IN) == 0 && level.block(entity.body.block_position()).block().name() == WATER;
            if bubbles { BUBBLE_GAUSSIANS } else { 0 }
        }
        _ => 0,
    };
    for _ in 0..gaussians {
        entity.random.next_gaussian();
    }
}
