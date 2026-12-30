use super::MobKind;
use super::ageable::walk_target_value;
use crate::game::spawning::SpawnView;

pub fn walk_target(kind: &MobKind) -> fn(&dyn SpawnView, [i32; 3]) -> f32 {
    match kind {
        MobKind::Fauna(super::fauna::Fauna::Bee(_)) => super::fauna::bee_walk_target_value,
        MobKind::Fauna(super::fauna::Fauna::Turtle(_)) => super::fauna::turtle_walk_target_value,
        MobKind::Fnf(fnf) if fnf.is_barnacle() => super::friendsandfoes::barnacle::walk_target_value,
        MobKind::Aether(aether) => aether.walk_target(),
        MobKind::BetterEnd(own) => own.walk_target(),
        MobKind::Pig(_)
        | MobKind::Cow(_)
        | MobKind::Moobloom(_)
        | MobKind::Fnf(_)
        | MobKind::Sheep(_)
        | MobKind::Chicken(_)
        | MobKind::Rabbit(_)
        | MobKind::Armadillo(_)
        | MobKind::Goat(_) | MobKind::Sniffer(_)
        | MobKind::Frog(_)
        | MobKind::Fauna(_)
        | MobKind::Equine(_)
        | MobKind::ArmorStand(_)
        | MobKind::Mannequin(_) => walk_target_value,
        MobKind::Mooshroom(_) => super::mooshroom::walk_target_value,
        MobKind::Villager(_) | MobKind::Trader(_) => |_, _| 0.0,
        MobKind::Aquatic(_) | MobKind::Axolotl(_) | MobKind::Allay(_) | MobKind::Nautilus(_) => super::aquatic::walk_target_value,
        MobKind::Zombie(_) => super::monster::walk_target_value,
        MobKind::Guardian(_) => super::guardian::walk_target_value,
        MobKind::Bat(_) => super::bat::walk_target_value,
        MobKind::Golem(_) => super::golem::walk_target_value,
        MobKind::Raider(raider) if raider.pillager() => super::raider::pillager_walk_target_value,
        MobKind::Raider(_) => super::raider::walk_target_value,
        MobKind::Hostile(hostile) => hostile.walk_target(),
        MobKind::Nether(nether) => nether.walk_target(),
        MobKind::HappyGhast(_) => super::happy_ghast::walk_target_value,
    }
}
