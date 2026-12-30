use calcite_random::{LegacyRandom, RandomSource};

use super::{MobKind, mooshroom, rabbit, sheep, state};
use crate::game::entities::data::SynchedData;
use crate::game::entities::entity::Entity;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Inherit {
    Mother,
    Father,
    Mutant,
    Mixed,
    Foal(super::equine::Foal),
}

impl Inherit {
    pub fn child_type(self) -> Option<usize> {
        match self {
            Inherit::Foal(foal) => calcite_data::entity_type_id(foal.breed.type_name()),
            _ => None,
        }
    }
}

pub type Draw = fn(&mut LegacyRandom, &SynchedData, &SynchedData) -> Inherit;

fn either_parent(random: &mut LegacyRandom, _mother: &SynchedData, _father: &SynchedData) -> Inherit {
    if random.next_boolean() { Inherit::Mother } else { Inherit::Father }
}

fn mixed(_random: &mut LegacyRandom, _mother: &SynchedData, _father: &SynchedData) -> Inherit {
    Inherit::Mixed
}

/// A child that has nothing of either parent to take, and draws nothing to choose: F&F's glare, whose
/// `getBreedOffspring` only makes one. Its crab and penguin lay eggs instead, and never get here.
fn neither(_random: &mut LegacyRandom, _mother: &SynchedData, _father: &SynchedData) -> Inherit {
    Inherit::Mother
}

pub fn draw(kind: &MobKind) -> Draw {
    match kind {
        MobKind::Pig(_)
        | MobKind::Cow(_)
        | MobKind::Chicken(_)
        | MobKind::Aquatic(_)
        | MobKind::Zombie(_) | MobKind::Hostile(_) | MobKind::Raider(_) | MobKind::Guardian(_) | MobKind::Bat(_) | MobKind::Golem(_)
        | MobKind::Fauna(_)
        | MobKind::Equine(_)
        | MobKind::Villager(_) | MobKind::Trader(_)
        | MobKind::ArmorStand(_)
        | MobKind::Mannequin(_) => either_parent,
        MobKind::Mooshroom(_) => mooshroom::offspring,
        MobKind::Moobloom(_) => either_parent,
        MobKind::Fnf(_) | MobKind::Aether(_) | MobKind::BetterEnd(_) => neither,
        MobKind::Sheep(_) | MobKind::Nether(_) => mixed,
        MobKind::Rabbit(_) => rabbit::offspring,
        MobKind::Armadillo(_) => either_parent,
        MobKind::Goat(_) => mixed,
        MobKind::Frog(_) => either_parent,
        MobKind::Axolotl(_) => super::axolotl::offspring,
        MobKind::Sniffer(_) | MobKind::Allay(_) | MobKind::Nautilus(_) | MobKind::HappyGhast(_) => either_parent,
    }
}

pub fn pass_on(child: &mut Entity, (mother, father): (&Entity, &Entity), (inherit, sound): (Inherit, Option<&'static str>), random: &mut LegacyRandom, biome: Option<u32>) {
    let parent = if inherit == Inherit::Father { father } else { mother };
    super::fauna::inherit_fox_variant(child, parent);
    super::fauna::inherit_panda_genes(child, mother, father);
    let Some(mob) = state(child) else {
        return;
    };
    match mob.kind {
        MobKind::Mooshroom(_) => return mooshroom::pass_on(&mut child.data, &mother.data, &father.data, inherit),
        MobKind::Moobloom(_) => return super::friendsandfoes::moobloom::pass_on(&mut child.data, &mother.data, &father.data, inherit),
        MobKind::Sheep(_) => {
            let color = sheep::mixed_color(&mother.data, &father.data, random);
            return sheep::set_color(&mut child.data, color);
        }
        MobKind::Rabbit(_) => {
            let mutant = rabbit::spawn_variant(biome, random);
            let variant = rabbit::inherited(&mother.data, &father.data, inherit, mutant);
            return rabbit::set_variant(child, variant);
        }
        MobKind::Fnf(_) => return super::friendsandfoes::glare::pass_on(child, mother),
        MobKind::Aether(_) => return super::aether::pass_on(child, (&mother.data, &father.data), random),
        MobKind::Armadillo(_) | MobKind::BetterEnd(_) => {}
        MobKind::Goat(_) => return super::goat::pass_on(child, (&mother.data, &father.data), random),
        MobKind::Nether(super::nether::Nether::Hoglin(_)) => return super::mob_mut(&mut child.behavior).persistence_required = true,
        MobKind::Frog(_) | MobKind::Sniffer(_) | MobKind::Allay(_) | MobKind::Nether(_) | MobKind::HappyGhast(_) => {}
        MobKind::Axolotl(_) => return super::axolotl::pass_on(child, (&mother.data, &father.data), inherit),
        MobKind::Nautilus(_) => return super::nautilus::pass_on(child, mother),
        MobKind::Pig(_)
        | MobKind::Cow(_)
        | MobKind::Chicken(_)
        | MobKind::Aquatic(_)
        | MobKind::Zombie(_) | MobKind::Hostile(_) | MobKind::Raider(_) | MobKind::Guardian(_) | MobKind::Bat(_) | MobKind::Golem(_)
        | MobKind::Fauna(_)
        | MobKind::Villager(_) | MobKind::Trader(_)
        | MobKind::ArmorStand(_)
        | MobKind::Mannequin(_) => {}
        MobKind::Equine(_) => return super::equine::pass_on(child, inherit),
    }
    let Some(variants) = mob.kind.variants() else {
        return;
    };
    child.data.set(variants.variant, parent.data.get(variants.variant).clone());
    super::fauna::pass_on(child, mother, father, sound, random);
}
