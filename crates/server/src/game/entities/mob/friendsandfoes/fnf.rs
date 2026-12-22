//! `MobKind::Fnf`: Friends & Foes' mobs behind one arm of `MobKind`, so Calcite's own files dispatch to the mod with a
//! line each and the mod's mobs live here. The moobloom, a cow at heart, keeps its own arm.

use calcite_ai::brain::PackedMemory;
use calcite_nbt::{Compound, Tag};
use calcite_random::LegacyRandom;

use super::super::ageable::Animal;
use super::super::thinker::Thinker;
use super::super::view::MobCtx;
use super::super::voice::Voice;
use super::super::MobState;
use super::{crab, crab_brain, penguin, penguin_brain};
use crate::game::entities::data::SynchedData;
use crate::physics::Dimensions;

pub enum Fnf {
    Crab(crab::Crab),
    Penguin(penguin::Penguin),
}

impl Fnf {
    /// The mob for an entity type's name, if it is one of F&F's here.
    pub fn of_type(name: &str) -> Option<Fnf> {
        Some(match name {
            crab::CRAB => Fnf::Crab(crab::Crab::default()),
            penguin::PENGUIN => Fnf::Penguin(penguin::Penguin::default()),
            _ => return None,
        })
    }

    /// The constructor's part after the mob's own: navigation, controls and path costs.
    pub fn constructed(mob: &mut MobState) {
        let super::super::MobKind::Fnf(fnf) = &mob.kind else {
            return;
        };
        match fnf {
            Fnf::Crab(_) => crab::constructed(mob),
            Fnf::Penguin(_) => penguin::constructed(mob),
        }
    }

    pub fn animal(&self) -> Option<&Animal> {
        match self {
            Fnf::Crab(crab) => Some(&crab.animal),
            Fnf::Penguin(penguin) => Some(&penguin.animal),
        }
    }

    pub fn animal_mut(&mut self) -> Option<&mut Animal> {
        match self {
            Fnf::Crab(crab) => Some(&mut crab.animal),
            Fnf::Penguin(penguin) => Some(&mut penguin.animal),
        }
    }

    /// The animal and, for a crab, its state, for the brain's context at once.
    pub fn split(&mut self) -> (Option<&mut Animal>, Option<&mut crab::CrabState>) {
        match self {
            Fnf::Crab(crab) => (Some(&mut crab.animal), Some(&mut crab.state)),
            Fnf::Penguin(penguin) => (Some(&mut penguin.animal), None),
        }
    }

    pub fn crab_mut(&mut self) -> Option<&mut crab::Crab> {
        match self {
            Fnf::Crab(crab) => Some(crab),
            _ => None,
        }
    }

    pub fn is_crab(&self) -> bool {
        matches!(self, Fnf::Crab(_))
    }

    pub fn is_penguin(&self) -> bool {
        matches!(self, Fnf::Penguin(_))
    }

    /// The class `LivingEntity.die` and friends name the mob by.
    pub fn class_name(&self) -> &'static str {
        match self {
            Fnf::Crab(_) => "CrabEntity",
            Fnf::Penguin(_) => "PenguinEntity",
        }
    }

    pub fn voice(&self, voice: Voice) -> Option<u32> {
        match self {
            Fnf::Crab(_) => crab::voice(voice),
            Fnf::Penguin(_) => penguin::voice(voice),
        }
    }

    /// The ambient sound's volume, where it isn't the mob's usual.
    pub fn ambient_volume(&self) -> Option<f32> {
        match self {
            Fnf::Penguin(_) => Some(penguin::AMBIENT_VOLUME),
            Fnf::Crab(_) => None,
        }
    }

    /// Whether the mob keeps quiet this time it would make its ambient sound (a penguin under water does).
    pub fn ambient_muted(&self, under_water: bool) -> bool {
        matches!(self, Fnf::Penguin(_)) && under_water
    }

    /// `nextStep`'s stride, where the mob overrides it.
    pub fn stride(&self) -> Option<f32> {
        Some(match self {
            Fnf::Crab(_) => crab::STRIDE,
            Fnf::Penguin(_) => penguin::STRIDE,
        })
    }

    pub fn food_rule(&self) -> fn(u32) -> bool {
        match self {
            Fnf::Crab(_) => crab::is_food,
            Fnf::Penguin(_) => penguin::is_food,
        }
    }

    /// `getSpeed`, where the mob ignores its move control's.
    pub fn speed(&self, baby: bool, under_water: bool) -> Option<f32> {
        Some(match self {
            Fnf::Crab(_) => crab::speed(baby),
            Fnf::Penguin(_) => penguin::speed(baby, under_water),
        })
    }

    pub fn dimensions(&self, adult: Dimensions, baby: bool, data: &SynchedData) -> Dimensions {
        match self {
            Fnf::Crab(_) => crab::dimensions(adult, baby, data),
            Fnf::Penguin(_) => penguin::dimensions(adult, baby),
        }
    }

    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        match self {
            Fnf::Crab(crab) => crab.save(data, put),
            Fnf::Penguin(_) => penguin::Penguin::save(data, put),
        }
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData, position: [f64; 3]) {
        match self {
            Fnf::Crab(crab) => crab.load(tag, data, position),
            Fnf::Penguin(_) => penguin::Penguin::load(tag, data),
        }
    }

    pub fn make_brain(&self, packed: Vec<PackedMemory>, random: &mut LegacyRandom) -> Thinker {
        match self {
            Fnf::Crab(_) => crab_brain::make_brain(packed, random),
            Fnf::Penguin(_) => penguin_brain::make_brain(packed, random),
        }
    }

    pub fn after_brain(&self) -> fn(&mut MobCtx<'_>) {
        match self {
            Fnf::Crab(_) => crab_brain::after_brain,
            Fnf::Penguin(_) => penguin_brain::after_brain,
        }
    }

    /// Whether the mob climbs where it is now (a crab on a wall), where it decides that itself.
    pub fn on_climbable(&self, data: &SynchedData) -> Option<bool> {
        match self {
            Fnf::Crab(crab) => Some(crab.state.on_climbable(data)),
            Fnf::Penguin(_) => None,
        }
    }

}
