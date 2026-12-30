use calcite_ai::{CubeAttackGoal, CubeFloatGoal, CubeKeepOnJumpingGoal, CubeRandomDirectionGoal, EndSlimeFaceTowardTargetGoal, EndSlimeMoveGoal, EndSlimeRandomLookGoal, EndSlimeSwimmingGoal, NearestAttackableTargetGoal, Prey};
use calcite_data::attribute_ids::{ARMOR, ATTACK_DAMAGE, MAX_HEALTH, MOVEMENT_SPEED};
use calcite_data::entity_data_ids::ABSTRACT_CUBE_MOB_ID_SIZE;
use calcite_nbt::{Compound, Tag};
use calcite_protocol::play::EntityValue;
use calcite_random::RandomSource;

use super::super::MobState;
use super::super::voice::{Voice, sound_id};
use super::sulfur::Sulfur;
use crate::game::entities::data::SynchedData;
use crate::game::play::attributes::Attributes;
use crate::physics::Dimensions;

pub const SLIME: &str = "minecraft:slime";
pub const MAGMA_CUBE: &str = "minecraft:magma_cube";
pub const SULFUR_CUBE: &str = "minecraft:sulfur_cube";
pub const END_SLIME: &str = "betterend:end_slime";
/// `EndSlimeEntity.VARIANT`, the slot after the size.
pub const END_VARIANT: u8 = SIZE + 1;
const VARIANT_KEY: &str = "Variant";
pub const SIZE: u8 = ABSTRACT_CUBE_MOB_ID_SIZE;
const MIN_SIZE: i32 = 1;
const MAX_SIZE: i32 = 127;
const SIZE_KEY: &str = "Size";
const WAS_ON_GROUND_KEY: &str = "wasOnGround";
const BASE_SPEED: f32 = 0.2;
const SPEED_PER_SIZE: f32 = 0.1;
const MAGMA_ARMOR_PER_SIZE: i32 = 3;
const SULFUR_HEALTH_PER_SIZE: i32 = 4;
const VOLUME_PER_SIZE: f32 = 0.4;
const JUMP_DELAY_SPREAD: i32 = 20;
const JUMP_DELAY_MIN: i32 = 10;
const MAGMA_JUMP_DELAY_SCALE: i32 = 4;
const PITCH_SPREAD: f32 = 0.2;
const TINY_PITCH: f32 = 1.4;
const BIG_PITCH: f32 = 0.8;
const MAGMA_JUMP_PER_SIZE: f32 = 0.1;
const MAGMA_LAVA_JUMP: f32 = 0.22;
const MAGMA_LAVA_JUMP_PER_SIZE: f32 = 0.05;
const MAGMA_EXTRA_DAMAGE: f32 = 2.0;
const SPAWN_SCALES: i32 = 3;
const BIGGER_SPAWN_CHANCE: f32 = 0.5;
const PLAYER_TARGET_INTERVAL: i32 = 10;
const PLAYER_TARGET_HEIGHT: f64 = 4.0;
const IRON_GOLEMS: &[&str] = &["minecraft:iron_golem"];
pub const ATTACK_SOUND: &str = "minecraft:entity.slime.attack";

pub enum Breed {
    Slime,
    Magma,
    Sulfur(Box<Sulfur>),
    /// Better End's, a `Slime` with goals of its own.
    End,
}

struct Sounds {
    big: &'static str,
    small: &'static str,
}

pub struct Cube {
    pub breed: Breed,
    size: i32,
    pub was_on_ground: bool,
}

impl Cube {
    pub fn create(name: &str) -> Option<Cube> {
        let breed = match name {
            SLIME => Breed::Slime,
            MAGMA_CUBE => Breed::Magma,
            SULFUR_CUBE => Breed::Sulfur(Box::default()),
            END_SLIME => Breed::End,
            _ => return None,
        };
        Some(Cube { breed, size: MIN_SIZE, was_on_ground: false })
    }

    pub fn class_name(&self) -> &'static str {
        match self.breed {
            Breed::Slime => "Slime",
            Breed::Magma => "MagmaCube",
            Breed::Sulfur(_) => "SulfurCube",
            Breed::End => "EndSlimeEntity",
        }
    }

    pub fn sulfur(&self) -> Option<&Sulfur> {
        match &self.breed {
            Breed::Sulfur(sulfur) => Some(sulfur),
            _ => None,
        }
    }

    pub fn sulfur_mut(&mut self) -> Option<&mut Sulfur> {
        match &mut self.breed {
            Breed::Sulfur(sulfur) => Some(sulfur),
            _ => None,
        }
    }

    pub fn end(&self) -> bool {
        matches!(self.breed, Breed::End)
    }

    fn magma(&self) -> bool {
        matches!(self.breed, Breed::Magma)
    }

    pub fn size(&self) -> i32 {
        self.size
    }

    pub fn tiny(&self) -> bool {
        self.size <= MIN_SIZE
    }

    pub fn set_size(&mut self, size: i32, data: &mut SynchedData, attributes: &mut Attributes) -> bool {
        let actual = size.clamp(MIN_SIZE, MAX_SIZE);
        let changed = data.int(SIZE) != actual;
        data.set(SIZE, EntityValue::Int(actual));
        self.size = actual;
        let health = match self.breed {
            Breed::Sulfur(_) => SULFUR_HEALTH_PER_SIZE * actual,
            Breed::Slime | Breed::Magma | Breed::End => actual * actual,
        };
        attributes.set_base(MAX_HEALTH, f64::from(health));
        attributes.set_base(MOVEMENT_SPEED, f64::from(BASE_SPEED + SPEED_PER_SIZE * actual as f32));
        if !matches!(self.breed, Breed::Sulfur(_)) {
            attributes.set_base(ATTACK_DAMAGE, f64::from(actual));
        }
        if self.magma() {
            attributes.set_base(ARMOR, f64::from(size.wrapping_mul(MAGMA_ARMOR_PER_SIZE)));
        }
        changed
    }

    pub fn dimensions(&self, adult: Dimensions) -> Dimensions {
        adult.scaled(self.size as f32)
    }

    pub fn sound_volume(&self) -> f32 {
        VOLUME_PER_SIZE * self.size as f32
    }

    fn sound(&self, slime: Sounds, magma: Sounds, sulfur: Sounds) -> u32 {
        let sounds = match self.breed {
            Breed::Slime | Breed::End => slime,
            Breed::Magma => magma,
            Breed::Sulfur(_) => sulfur,
        };
        sound_id(if self.tiny() { sounds.small } else { sounds.big })
    }

    pub fn voice(&self, voice: Voice) -> Option<u32> {
        match voice {
            Voice::Hurt => Some(self.sound(
                Sounds { big: "minecraft:entity.slime.hurt", small: "minecraft:entity.slime.hurt_small" },
                Sounds { big: "minecraft:entity.magma_cube.hurt", small: "minecraft:entity.magma_cube.hurt_small" },
                Sounds { big: "minecraft:entity.sulfur_cube.hurt", small: "minecraft:entity.small_sulfur_cube.hurt" },
            )),
            Voice::Death => Some(self.sound(
                Sounds { big: "minecraft:entity.slime.death", small: "minecraft:entity.slime.death_small" },
                Sounds { big: "minecraft:entity.magma_cube.death", small: "minecraft:entity.magma_cube.death_small" },
                Sounds { big: "minecraft:entity.sulfur_cube.death", small: "minecraft:entity.small_sulfur_cube.death" },
            )),
            Voice::Ambient | Voice::Eat | Voice::Step => None,
        }
    }

    pub fn squish_sound(&self, swallowed: bool) -> u32 {
        let sulfur = if swallowed { "minecraft:entity.sulfur_cube.bounce" } else { "minecraft:entity.sulfur_cube.squish" };
        self.sound(
            Sounds { big: "minecraft:entity.slime.squish", small: "minecraft:entity.slime.squish_small" },
            Sounds { big: "minecraft:entity.magma_cube.squish", small: "minecraft:entity.magma_cube.squish_small" },
            Sounds { big: sulfur, small: "minecraft:entity.small_sulfur_cube.squish" },
        )
    }

    pub fn jump_sound(&self) -> u32 {
        self.sound(
            Sounds { big: "minecraft:entity.slime.jump", small: "minecraft:entity.slime.jump_small" },
            Sounds { big: "minecraft:entity.magma_cube.jump", small: "minecraft:entity.magma_cube.jump" },
            Sounds { big: "minecraft:entity.sulfur_cube.jump", small: "minecraft:entity.small_sulfur_cube.jump" },
        )
    }

    pub fn jump_pitch(&self, random: &mut impl RandomSource) -> f32 {
        let adjuster = if self.tiny() { TINY_PITCH } else { BIG_PITCH };
        ((random.next_float() - random.next_float()) * PITCH_SPREAD + 1.0) * adjuster
    }

    pub fn jump_delay(&self, random: &mut impl RandomSource) -> i32 {
        let delay = random.next_int_bounded(JUMP_DELAY_SPREAD) + JUMP_DELAY_MIN;
        if self.magma() { delay * MAGMA_JUMP_DELAY_SCALE } else { delay }
    }

    pub fn deals_damage(&self, effective_ai: bool) -> bool {
        match self.breed {
            Breed::Slime | Breed::End => !self.tiny() && effective_ai,
            Breed::Magma => effective_ai,
            Breed::Sulfur(_) => false,
        }
    }

    pub fn attack_damage(&self, attribute: f64) -> f32 {
        let damage = attribute as f32;
        if self.magma() { damage + MAGMA_EXTRA_DAMAGE } else { damage }
    }

    pub fn ground_jump(&self, power: f32) -> f32 {
        if self.magma() { power + self.size as f32 * MAGMA_JUMP_PER_SIZE } else { power }
    }

    pub fn lava_jump(&self) -> Option<f32> {
        self.magma().then(|| MAGMA_LAVA_JUMP + self.size as f32 * MAGMA_LAVA_JUMP_PER_SIZE)
    }

    pub fn spawn_size(random: &mut impl RandomSource, special: f32) -> i32 {
        let mut scale = random.next_int_bounded(SPAWN_SCALES);
        if scale < 2 && random.next_float() < BIGGER_SPAWN_CHANCE * special {
            scale += 1;
        }
        1 << scale
    }

    pub fn save(&self, data: &SynchedData, put: &mut impl FnMut(&str, Tag)) {
        put(SIZE_KEY, Tag::Int(self.size - 1));
        put(WAS_ON_GROUND_KEY, Tag::Byte(i8::from(self.was_on_ground)));
        if let Breed::Sulfur(sulfur) = &self.breed {
            sulfur.save(data, put);
        }
        if self.end() {
            put(VARIANT_KEY, Tag::Int(data.int(END_VARIANT)));
        }
    }

    pub fn load_size(&mut self, tag: &Compound, data: &mut SynchedData, attributes: &mut Attributes) {
        if let Breed::Sulfur(sulfur) = &mut self.breed {
            sulfur.load(tag, data);
        }
        self.set_size(tag.int(SIZE_KEY).unwrap_or(0).wrapping_add(1), data, attributes);
    }

    pub fn load(&mut self, tag: &Compound, data: &mut SynchedData) {
        self.was_on_ground = tag.boolean(WAS_ON_GROUND_KEY).unwrap_or(false);
        if self.end()
            && let Some(variant) = tag.int(VARIANT_KEY)
        {
            data.set(END_VARIANT, EntityValue::Int(variant));
        }
    }
}

pub fn register_goals(mob: &mut MobState) {
    let sulfur = matches!(&mob.kind, super::super::MobKind::Hostile(super::Hostile::Cube(cube)) if cube.sulfur().is_some());
    let end = matches!(&mob.kind, super::super::MobKind::Hostile(super::Hostile::Cube(cube)) if cube.end());
    mob.navigation.path.set_can_float(true);
    let goals = &mut mob.selectors.goals;
    if end {
        goals.add_goal(1, Box::new(EndSlimeSwimmingGoal));
        goals.add_goal(2, Box::new(EndSlimeFaceTowardTargetGoal::default()));
        goals.add_goal(3, Box::new(EndSlimeRandomLookGoal::default()));
        goals.add_goal(5, Box::new(EndSlimeMoveGoal));
    } else {
        goals.add_goal(1, Box::new(CubeFloatGoal));
        goals.add_goal(4, Box::new(CubeRandomDirectionGoal::default()));
        goals.add_goal(5, Box::new(CubeKeepOnJumpingGoal));
        if sulfur {
            super::sulfur_goals::add_behaviour_goals(mob);
            return;
        }
        goals.add_goal(2, Box::new(CubeAttackGoal::default()));
    }
    let targets = &mut mob.selectors.targets;
    let players = NearestAttackableTargetGoal::with(Prey::Players, PLAYER_TARGET_INTERVAL, true, None).within_height(PLAYER_TARGET_HEIGHT);
    targets.add_goal(1, Box::new(players));
    targets.add_goal(3, Box::new(NearestAttackableTargetGoal::new(Prey::Kinds(IRON_GOLEMS), true)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spawn_sizes_are_powers_of_two() {
        let mut random = calcite_random::LegacyRandom::new(42);
        for _ in 0..64 {
            assert!(matches!(Cube::spawn_size(&mut random, 1.0), 1 | 2 | 4));
        }
    }

    #[test]
    fn magma_cubes_wait_four_times_longer() {
        let slime = Cube::create(SLIME).expect("slimes are cubes");
        let magma = Cube::create(MAGMA_CUBE).expect("magma cubes are cubes");
        let mut first = calcite_random::LegacyRandom::new(7);
        let mut second = calcite_random::LegacyRandom::new(7);
        assert_eq!(slime.jump_delay(&mut first) * 4, magma.jump_delay(&mut second));
    }
}
