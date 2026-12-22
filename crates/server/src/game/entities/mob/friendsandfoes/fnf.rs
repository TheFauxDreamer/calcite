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
use super::super::ageable::Ageable;
use super::{crab, crab_brain, glare, glare_brain, penguin, penguin_brain, rascal, rascal_brain};
use crate::game::entities::data::SynchedData;
use crate::physics::Dimensions;

pub enum Fnf {
    Crab(crab::Crab),
    Penguin(penguin::Penguin),
    Rascal(rascal::Rascal),
    Glare(glare::Glare),
}

impl Fnf {
    /// The mob for an entity type's name, if it is one of F&F's here.
    pub fn of_type(name: &str) -> Option<Fnf> {
        Some(match name {
            crab::CRAB => Fnf::Crab(crab::Crab::default()),
            penguin::PENGUIN => Fnf::Penguin(penguin::Penguin::default()),
            rascal::RASCAL => Fnf::Rascal(rascal::Rascal::default()),
            glare::GLARE => Fnf::Glare(glare::Glare::default()),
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
            Fnf::Rascal(_) => rascal::constructed(mob),
            Fnf::Glare(_) => glare::constructed(mob),
        }
    }

    pub fn animal(&self) -> Option<&Animal> {
        match self {
            Fnf::Crab(crab) => Some(&crab.animal),
            Fnf::Penguin(penguin) => Some(&penguin.animal),
            Fnf::Glare(glare) => Some(&glare.animal),
            Fnf::Rascal(_) => None,
        }
    }

    pub fn animal_mut(&mut self) -> Option<&mut Animal> {
        match self {
            Fnf::Crab(crab) => Some(&mut crab.animal),
            Fnf::Penguin(penguin) => Some(&mut penguin.animal),
            Fnf::Glare(glare) => Some(&mut glare.animal),
            Fnf::Rascal(_) => None,
        }
    }

    /// The age of a mob that ages without being an animal (the rascal).
    pub fn ageable(&self) -> Option<&Ageable> {
        match self {
            Fnf::Rascal(rascal) => Some(&rascal.ageable),
            _ => self.animal().map(|animal| &animal.ageable),
        }
    }

    pub fn ageable_mut(&mut self) -> Option<&mut Ageable> {
        match self {
            Fnf::Rascal(rascal) => Some(&mut rascal.ageable),
            _ => self.animal_mut().map(|animal| &mut animal.ageable),
        }
    }

    /// The animal and the mob's own state, for the brain's context at once.
    pub fn split(&mut self) -> (Option<&mut Animal>, super::FnfParts<'_>) {
        match self {
            Fnf::Crab(crab) => (Some(&mut crab.animal), super::FnfParts { crab: Some(&mut crab.state), ..Default::default() }),
            Fnf::Penguin(penguin) => (Some(&mut penguin.animal), super::FnfParts::default()),
            Fnf::Rascal(rascal) => (None, super::FnfParts { rascal: Some(&mut rascal.state), ..Default::default() }),
            Fnf::Glare(glare) => (Some(&mut glare.animal), super::FnfParts { glare: Some(&mut glare.state), pet: Some(&mut glare.pet), ..Default::default() }),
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

    pub fn is_glare(&self) -> bool {
        matches!(self, Fnf::Glare(_))
    }

    pub fn pet(&self) -> Option<&super::super::fauna::Pet> {
        match self {
            Fnf::Glare(glare) => Some(&glare.pet),
            _ => None,
        }
    }

    pub fn glare_mut(&mut self) -> Option<&mut glare::Glare> {
        match self {
            Fnf::Glare(glare) => Some(glare),
            _ => None,
        }
    }

    pub fn is_rascal(&self) -> bool {
        matches!(self, Fnf::Rascal(_))
    }

    pub fn rascal_state(&self) -> Option<&rascal::RascalState> {
        match self {
            Fnf::Rascal(rascal) => Some(&rascal.state),
            _ => None,
        }
    }

    pub fn rascal_state_mut(&mut self) -> Option<&mut rascal::RascalState> {
        match self {
            Fnf::Rascal(rascal) => Some(&mut rascal.state),
            _ => None,
        }
    }

    /// The class `LivingEntity.die` and friends name the mob by.
    pub fn class_name(&self) -> &'static str {
        match self {
            Fnf::Crab(_) => "CrabEntity",
            Fnf::Penguin(_) => "PenguinEntity",
            Fnf::Rascal(_) => "RascalEntity",
            Fnf::Glare(_) => "GlareEntity",
        }
    }

    pub fn voice(&self, voice: Voice) -> Option<u32> {
        match self {
            Fnf::Crab(_) => crab::voice(voice),
            Fnf::Penguin(_) => penguin::voice(voice),
            Fnf::Rascal(_) => rascal::voice(voice),
            Fnf::Glare(_) => glare::voice(voice),
        }
    }

    /// The ambient sound's volume, where it isn't the mob's usual.
    pub fn ambient_volume(&self) -> Option<f32> {
        match self {
            Fnf::Penguin(_) => Some(penguin::AMBIENT_VOLUME),
            Fnf::Crab(_) | Fnf::Rascal(_) | Fnf::Glare(_) => None,
        }
    }

    /// The ambient sound of a mob that plays its own, without drawing a pitch from its random (the rascal).
    pub fn own_ambient_sound(&self, data: &SynchedData, position: [f64; 3]) -> Option<Option<crate::game::entities::tick::Effect>> {
        match self {
            Fnf::Rascal(rascal) => Some(rascal::ambient_sound_of(&rascal.state, data, position)),
            Fnf::Glare(_) => Some(glare::ambient_sound(data, position)),
            _ => None,
        }
    }

    /// The hurt sound of a mob that plays its own, without drawing a pitch from its random (the rascal).
    pub fn own_hurt_sound(&self, data: &SynchedData, position: [f64; 3]) -> Option<Option<crate::game::entities::tick::Effect>> {
        match self {
            Fnf::Rascal(_) => Some(rascal::hurt_sound_of(data, position)),
            Fnf::Glare(_) => Some(glare::hurt_sound(data, position)),
            _ => None,
        }
    }

    /// `removeWhenFarAway`: the animals stay, the rascal goes.
    pub fn remove_when_far_away(&self) -> bool {
        matches!(self, Fnf::Rascal(_))
    }

    /// Whether the mob keeps quiet this time it would make its ambient sound (a penguin under water does).
    pub fn ambient_muted(&self, under_water: bool) -> bool {
        matches!(self, Fnf::Penguin(_)) && under_water
    }

    /// `nextStep`'s stride, where the mob overrides it.
    pub fn stride(&self) -> Option<f32> {
        match self {
            Fnf::Crab(_) => Some(crab::STRIDE),
            Fnf::Penguin(_) => Some(penguin::STRIDE),
            Fnf::Rascal(_) | Fnf::Glare(_) => None,
        }
    }

    /// The step sound, which the crab and penguin play themselves after the move.
    pub fn step_sound(&self) -> crate::game::play::body::StepSound {
        match self {
            Fnf::Rascal(rascal) => rascal::step_sound(&rascal.state),
            Fnf::Glare(_) => crate::game::play::body::StepSound::Silent,
            _ => crate::game::play::body::StepSound::Deferred,
        }
    }

    pub fn food_rule(&self) -> fn(u32) -> bool {
        match self {
            Fnf::Crab(_) => crab::is_food,
            Fnf::Penguin(_) => penguin::is_food,
            Fnf::Rascal(_) => |_| false,
            Fnf::Glare(_) => glare::is_food,
        }
    }

    /// `getSpeed`, where the mob ignores its move control's.
    pub fn speed(&self, baby: bool, under_water: bool) -> Option<f32> {
        match self {
            Fnf::Crab(_) => Some(crab::speed(baby)),
            Fnf::Penguin(_) => Some(penguin::speed(baby, under_water)),
            Fnf::Glare(_) => Some(glare::speed(baby)),
            Fnf::Rascal(_) => None,
        }
    }

    pub fn dimensions(&self, adult: Dimensions, baby: bool, data: &SynchedData) -> Dimensions {
        match self {
            Fnf::Crab(_) => crab::dimensions(adult, baby, data),
            Fnf::Penguin(_) => penguin::dimensions(adult, baby),
            Fnf::Rascal(_) => adult,
            Fnf::Glare(glare) => glare::dimensions(adult, baby, glare.state.refreshed),
        }
    }

    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        match self {
            Fnf::Crab(crab) => crab.save(data, put),
            Fnf::Penguin(_) => penguin::Penguin::save(data, put),
            Fnf::Glare(glare) => glare.save(data, put),
            Fnf::Rascal(_) => {}
        }
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData, position: [f64; 3], living: &mut super::super::living::Living) {
        match self {
            Fnf::Crab(crab) => crab.load(tag, data, position),
            Fnf::Penguin(_) => penguin::Penguin::load(tag, data),
            Fnf::Glare(glare) => glare.load(tag, data, living),
            Fnf::Rascal(_) => {}
        }
    }

    pub fn make_brain(&self, packed: Vec<PackedMemory>, random: &mut LegacyRandom) -> Thinker {
        match self {
            Fnf::Crab(_) => crab_brain::make_brain(packed, random),
            Fnf::Penguin(_) => penguin_brain::make_brain(packed, random),
            Fnf::Rascal(_) => rascal_brain::make_brain(packed, random),
            Fnf::Glare(_) => glare_brain::make_brain(packed, random),
        }
    }

    pub fn after_brain(&self) -> fn(&mut MobCtx<'_>) {
        match self {
            Fnf::Crab(_) => crab_brain::after_brain,
            Fnf::Penguin(_) => penguin_brain::after_brain,
            Fnf::Rascal(_) => rascal_brain::after_brain,
            Fnf::Glare(_) => glare_brain::after_brain,
        }
    }

    /// Whether the mob climbs where it is now (a crab on a wall), where it decides that itself.
    pub fn on_climbable(&self, data: &SynchedData) -> Option<bool> {
        match self {
            Fnf::Crab(crab) => Some(crab.state.on_climbable(data)),
            Fnf::Penguin(_) | Fnf::Rascal(_) | Fnf::Glare(_) => None,
        }
    }

}
