use calcite_ai::{AvoidEntityGoal, FishSwimGoal, FollowFlockLeaderGoal, MoveStyle, PanicGoal, PufferfishPuffGoal, Threats};
use calcite_data::attribute_ids::SCALE as SCALE_ATTRIBUTE;
use calcite_data::entity_data_ids::ABSTRACT_FISH_FROM_BUCKET;
use calcite_nbt::{Compound, Tag};
use calcite_pathfinding::{NavigationKind, PathType};
use calcite_protocol::play::EntityValue;
use calcite_random::{LegacyRandom, RandomSource};

use super::super::navigation::Navigation;
use super::super::voice::{Voice, sound_effect, sound_id};
use super::super::{MobKind, MobState, mob_mut};
use super::Aquatic;
use super::tadpole::{self, TADPOLE, Tadpole};
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::Entity;
use crate::game::entities::tick::Effect;
use crate::game::play::attributes::Attributes;
use crate::game::play::body::{Body, Physique, Place};
use crate::physics::Dimensions;

pub const COD: &str = "minecraft:cod";
pub const SALMON: &str = "minecraft:salmon";
pub const PUFFERFISH: &str = "minecraft:pufferfish";
pub const TROPICAL_FISH: &str = "minecraft:tropical_fish";
pub const END_FISH: &str = "betterend:end_fish";
pub const CUBOZOA: &str = "betterend:cubozoa";
/// `VARIANT` and `SCALE` of both `EndFishEntity` and `CubozoaEntity`.
const END_VARIANT: u8 = ABSTRACT_FISH_FROM_BUCKET + 1;
const END_SCALE: u8 = END_VARIANT + 1;
const VARIANT_KEY: &str = "Variant";
const SCALE_KEY: &str = "Scale";
/// How many looks an end fish has, and those only found in the Sulphur Springs after them.
const END_FISH_VARIANTS: i32 = 5;
const SULPHUR_FISH_VARIANTS: i32 = 3;
const SULPHUR_CUBOZOA: i32 = 1;
const END_SCALES: i32 = 16;
const SCALE_STEPS: f32 = 32.0;
const SMALLEST: f32 = 0.75;
pub const SOUND_VOLUME: f32 = 1.0;
const FROM_BUCKET: &str = "FromBucket";
const PANIC_SPEED: f64 = 1.25;
const AVOID_DISTANCE: f32 = 8.0;
const AVOID_WALK_SPEED: f64 = 1.6;
const AVOID_SPRINT_SPEED: f64 = 1.4;
const MAX_SCHOOL_SIZE: i32 = 8;
const SALMON_SCHOOL_SIZE: i32 = 5;
const SWIM_SOUND: &str = "minecraft:entity.fish.swim";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FishKind {
    Cod,
    Salmon,
    Pufferfish,
    TropicalFish,
    Tadpole(Tadpole),
    /// Better End's.
    EndFish,
    Cubozoa,
}

struct Species {
    class: &'static str,
    bucket: &'static str,
    pickup: &'static str,
    ambient: Option<&'static str>,
    hurt: &'static str,
    death: &'static str,
    flop: &'static str,
}

const COD_SPECIES: Species = Species {
    class: "Cod",
    bucket: "minecraft:cod_bucket",
    pickup: FISH_PICKUP,
    ambient: Some("minecraft:entity.cod.ambient"),
    hurt: "minecraft:entity.cod.hurt",
    death: "minecraft:entity.cod.death",
    flop: "minecraft:entity.cod.flop",
};
const SALMON_SPECIES: Species = Species {
    class: "Salmon",
    bucket: "minecraft:salmon_bucket",
    pickup: FISH_PICKUP,
    ambient: Some("minecraft:entity.salmon.ambient"),
    hurt: "minecraft:entity.salmon.hurt",
    death: "minecraft:entity.salmon.death",
    flop: "minecraft:entity.salmon.flop",
};
const PUFFERFISH_SPECIES: Species = Species {
    class: "Pufferfish",
    bucket: "minecraft:pufferfish_bucket",
    pickup: FISH_PICKUP,
    ambient: None,
    hurt: "minecraft:entity.puffer_fish.hurt",
    death: "minecraft:entity.puffer_fish.death",
    flop: "minecraft:entity.puffer_fish.flop",
};
const TROPICAL_SPECIES: Species = Species {
    class: "TropicalFish",
    bucket: "minecraft:tropical_fish_bucket",
    pickup: FISH_PICKUP,
    ambient: Some("minecraft:entity.tropical_fish.ambient"),
    hurt: "minecraft:entity.tropical_fish.hurt",
    death: "minecraft:entity.tropical_fish.death",
    flop: "minecraft:entity.tropical_fish.flop",
};

const TADPOLE_SPECIES: Species = Species {
    class: "Tadpole",
    bucket: "minecraft:tadpole_bucket",
    pickup: "minecraft:item.bucket.fill_tadpole",
    ambient: None,
    hurt: "minecraft:entity.tadpole.hurt",
    death: "minecraft:entity.tadpole.death",
    flop: "minecraft:entity.tadpole.flop",
};
const END_FISH_SPECIES: Species = Species {
    class: "EndFishEntity",
    bucket: "betterend:bucket_end_fish",
    pickup: FISH_PICKUP,
    ambient: Some("minecraft:entity.salmon.ambient"),
    hurt: "minecraft:entity.salmon.hurt",
    death: "minecraft:entity.salmon.death",
    flop: "minecraft:entity.tropical_fish.flop",
};
const CUBOZOA_SPECIES: Species = Species {
    class: "CubozoaEntity",
    bucket: "betterend:bucket_cubozoa",
    pickup: FISH_PICKUP,
    ambient: None,
    hurt: "minecraft:entity.generic.hurt",
    death: "minecraft:entity.generic.death",
    flop: "minecraft:entity.salmon.flop",
};
const FISH_PICKUP: &str = "minecraft:item.bucket.fill_fish";

pub struct Fish {
    pub kind: FishKind,
    pub leader: Option<i32>,
    pub school_size: i32,
    pub puffing: super::pufferfish::Puffing,
    pub school: bool,
}

pub fn set_from_bucket(data: &mut SynchedData, from_bucket: bool) {
    data.set(ABSTRACT_FISH_FROM_BUCKET, EntityValue::Bool(from_bucket));
}

pub fn is_cubozoa(entity: &Entity) -> bool {
    matches!(super::super::state(entity).map(|mob| &mob.kind), Some(MobKind::Aquatic(Aquatic::Fish(fish))) if fish.kind == FishKind::Cubozoa)
}

/// Whether the mob hurts the players that touch it as a pufferfish does.
pub fn stings(entity: &Entity) -> bool {
    super::is_pufferfish(entity) || is_cubozoa(entity)
}

pub fn swim_sound() -> u32 {
    sound_id(SWIM_SOUND)
}

impl Fish {
    pub fn create(name: &str) -> Option<Fish> {
        let kind = match name {
            COD => FishKind::Cod,
            SALMON => FishKind::Salmon,
            PUFFERFISH => FishKind::Pufferfish,
            TROPICAL_FISH => FishKind::TropicalFish,
            TADPOLE => FishKind::Tadpole(Tadpole::default()),
            END_FISH => FishKind::EndFish,
            CUBOZOA => FishKind::Cubozoa,
            _ => return None,
        };
        Some(Fish { kind, leader: None, school_size: 1, puffing: super::pufferfish::Puffing::default(), school: true })
    }

    fn species(&self) -> &'static Species {
        match self.kind {
            FishKind::Cod => &COD_SPECIES,
            FishKind::Salmon => &SALMON_SPECIES,
            FishKind::Pufferfish => &PUFFERFISH_SPECIES,
            FishKind::TropicalFish => &TROPICAL_SPECIES,
            FishKind::Tadpole(_) => &TADPOLE_SPECIES,
            FishKind::EndFish => &END_FISH_SPECIES,
            FishKind::Cubozoa => &CUBOZOA_SPECIES,
        }
    }

    pub fn schooling(&self) -> bool {
        matches!(self.kind, FishKind::Cod | FishKind::Salmon | FishKind::TropicalFish | FishKind::EndFish | FishKind::Cubozoa)
    }

    pub fn counts_as_from_bucket(&self, data: &SynchedData) -> bool {
        match self.kind {
            FishKind::Tadpole(_) => true,
            FishKind::Cod | FishKind::Salmon | FishKind::Pufferfish | FishKind::TropicalFish | FishKind::EndFish | FishKind::Cubozoa => data.boolean(ABSTRACT_FISH_FROM_BUCKET),
        }
    }

    pub fn tadpole(&self) -> bool {
        matches!(self.kind, FishKind::Tadpole(_))
    }

    pub fn pickup_sound(&self) -> &'static str {
        self.species().pickup
    }

    pub fn bucket_tags(&self, data: &SynchedData, tag: &mut Compound) {
        let keys = match &self.kind {
            FishKind::Tadpole(tadpole) => return tadpole.bucket_tags(data, tag),
            // Nothing reads these back: a fish out of a bucket is a new one.
            FishKind::EndFish => ["variant", "scale"],
            FishKind::Cubozoa => [VARIANT_KEY, SCALE_KEY],
            _ => return,
        };
        for (key, slot) in keys.into_iter().zip([END_VARIANT, END_SCALE]) {
            tag.insert(key.to_owned(), Tag::Int(data.int(slot)));
        }
    }

    pub fn max_school_size(&self) -> i32 {
        match self.kind {
            FishKind::Salmon => SALMON_SCHOOL_SIZE,
            FishKind::Cod | FishKind::Pufferfish | FishKind::TropicalFish | FishKind::Tadpole(_) | FishKind::EndFish | FishKind::Cubozoa => MAX_SCHOOL_SIZE,
        }
    }

    pub fn class_name(&self) -> &'static str {
        self.species().class
    }

    pub fn bucket(&self) -> &'static str {
        self.species().bucket
    }

    pub fn voice(&self, voice: Voice) -> Option<u32> {
        let species = self.species();
        let name = match voice {
            Voice::Ambient => species.ambient?,
            Voice::Hurt => species.hurt,
            Voice::Death => species.death,
            Voice::Eat | Voice::Step => return None,
        };
        Some(sound_id(name))
    }

    pub fn flop_sound(&self) -> u32 {
        sound_id(self.species().flop)
    }

    pub fn dimensions(&self, adult: Dimensions, data: &SynchedData) -> Dimensions {
        let scale = match self.kind {
            FishKind::Salmon => super::fish_variants::salmon_scale(data),
            FishKind::Pufferfish => super::pufferfish::scale(data),
            FishKind::Cod | FishKind::TropicalFish | FishKind::Tadpole(_) | FishKind::EndFish | FishKind::Cubozoa => return adult,
        };
        Dimensions { width: adult.width * scale, height: adult.height * scale, eye_height: adult.eye_height * scale }
    }

    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        put(FROM_BUCKET, Tag::Byte(i8::from(self.counts_as_from_bucket(data))));
        match &self.kind {
            FishKind::Salmon => super::fish_variants::save_salmon(data, put),
            FishKind::Pufferfish => super::pufferfish::save(data, put),
            FishKind::TropicalFish => super::fish_variants::save_tropical(data, put),
            FishKind::Tadpole(tadpole) => tadpole.save(data, put),
            FishKind::EndFish | FishKind::Cubozoa => {
                let variant = data.int(END_VARIANT);
                put(VARIANT_KEY, Tag::Int(if self.kind == FishKind::Cubozoa { i32::from(variant as i8) } else { variant }));
                put(SCALE_KEY, Tag::Int(data.int(END_SCALE)));
            }
            FishKind::Cod => {}
        }
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData, attributes: &mut Attributes) {
        if let FishKind::Tadpole(tadpole) = &mut self.kind {
            tadpole.load(tag, data);
            return;
        }
        set_from_bucket(data, tag.boolean(FROM_BUCKET).unwrap_or(false));
        match self.kind {
            FishKind::Salmon => super::fish_variants::load_salmon(tag, data),
            FishKind::Pufferfish => super::pufferfish::load(tag, data),
            FishKind::TropicalFish => super::fish_variants::load_tropical(tag, data),
            FishKind::EndFish | FishKind::Cubozoa => {
                for (key, slot) in [(VARIANT_KEY, END_VARIANT), (SCALE_KEY, END_SCALE)] {
                    if let Some(value) = tag.int(key) {
                        data.set(slot, EntityValue::Int(value));
                    }
                }
                scale_by_data(data, attributes);
            }
            FishKind::Cod | FishKind::Tadpole(_) => {}
        }
    }

    pub fn register_goals(kind: FishKind, schooling: bool, mob: &mut MobState, random: &mut LegacyRandom) {
        Fish::register_fish_goals((schooling, kind == FishKind::Pufferfish), mob, random);
        if let FishKind::Tadpole(_) = kind {
            tadpole::constructed(mob);
        }
    }

    fn register_fish_goals((schooling, puffs): (bool, bool), mob: &mut MobState, random: &mut LegacyRandom) {
        mob.navigation = Navigation::of(NavigationKind::WaterBound { allow_breaching: false }, &mob.living);
        mob.navigation.malus.set(PathType::Water, 0.0);
        mob.controls.movement.style = MoveStyle::Fish;
        let goals = &mut mob.selectors.goals;
        goals.add_goal(0, Box::new(PanicGoal::new(PANIC_SPEED)));
        goals.add_goal(2, Box::new(AvoidEntityGoal::new(Threats::Players, AVOID_DISTANCE, AVOID_WALK_SPEED, AVOID_SPRINT_SPEED)));
        goals.add_goal(4, Box::new(FishSwimGoal::default()));
        if puffs {
            goals.add_goal(1, Box::new(PufferfishPuffGoal));
        }
        if schooling {
            goals.add_goal(5, Box::new(FollowFlockLeaderGoal::new(random)));
        }
    }
}

/// `updateScaleAttribute`.
fn scale_by_data(data: &SynchedData, attributes: &mut Attributes) {
    attributes.set_base(SCALE_ATTRIBUTE, f64::from(data.int(END_SCALE) as f32 / SCALE_STEPS + SMALLEST));
}

/// What the constructors of Better End's fish draw, before the entity's random has its seed.
pub fn constructed_data(kind: &MobKind, data: &mut SynchedData, attributes: &mut Attributes) {
    let MobKind::Aquatic(Aquatic::Fish(Fish { kind: kind @ (FishKind::EndFish | FishKind::Cubozoa), .. })) = kind else {
        return;
    };
    let mut random = LegacyRandom::new(calcite_random::unique_seed());
    if *kind == FishKind::EndFish {
        data.set(END_VARIANT, EntityValue::Int(random.next_int_bounded(END_FISH_VARIANTS)));
    }
    data.set(END_SCALE, EntityValue::Int(random.next_int_bounded(END_SCALES)));
    scale_by_data(data, attributes);
}

/// `finalizeSpawn` of Better End's fish after a fish's own: other looks in the Sulphur Springs, and its size.
pub(super) fn finalize_end_fish(entity: &mut Entity, kind: FishKind, sulphur: bool) {
    if sulphur {
        let variant = if kind == FishKind::Cubozoa { SULPHUR_CUBOZOA } else { entity.random.next_int_bounded(SULPHUR_FISH_VARIANTS) + END_FISH_VARIANTS };
        entity.data.set(END_VARIANT, EntityValue::Int(variant));
    }
    let living = &mut mob_mut(&mut entity.behavior).living;
    living.applied_scale = living.attributes.scale();
}

const FLOP_SPREAD: f32 = 0.05;
const FLOP_LIFT: f64 = 0.4f32 as f64;
const WATER_PUSH: f32 = 0.01;
const WATER_SPEED_KEPT: f64 = 0.9;
const IDLE_SINK: f64 = 0.005;

pub fn flop(entity: &mut Entity, effects: &mut Vec<Effect>) {
    let Some(MobKind::Aquatic(Aquatic::Fish(fish))) = super::super::state(entity).map(|mob| &mob.kind) else {
        return;
    };
    let [vertical, _] = entity.body.collisions();
    if entity.in_water() || !entity.body.on_ground || !vertical {
        return;
    }
    let sound = fish.flop_sound();
    let random = &mut entity.random;
    let dx = (random.next_float() * 2.0 - 1.0) * FLOP_SPREAD;
    let dz = (random.next_float() * 2.0 - 1.0) * FLOP_SPREAD;
    let body = &mut entity.body;
    body.delta = [body.delta[0] + f64::from(dx), body.delta[1] + FLOP_LIFT, body.delta[2] + f64::from(dz)];
    body.on_ground = false;
    body.needs_sync = true;
    let position = entity.body.position;
    let Entity { data, random, behavior, .. } = entity;
    let voicing = mob_mut(behavior).voicing();
    effects.extend(sound_effect(data, random, position, sound, &voicing));
}

pub fn travel_in_water(body: &mut Body, place: &Place, physique: &Physique, input: [f32; 3], targeting: bool) {
    body.move_relative(WATER_PUSH, input);
    let delta = body.delta;
    body.move_by(place, physique, delta);
    body.delta = body.delta.map(|axis| axis * WATER_SPEED_KEPT);
    if !targeting {
        body.delta[1] -= IDLE_SINK;
    }
}
