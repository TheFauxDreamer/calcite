use super::MobKind;
use super::aquatic::Aquatic;
use super::fauna::Fauna;
use super::golem::Golem;
use super::hostile::Hostile;
use super::nether::Nether;
use super::raider::is_ravager;
use crate::game::entities::entity::{Behavior, Entity};

pub enum SpawnObstruction {
    LiquidAndEntities,
    Entities,
    Liquid,
    Ocelot,
    Warden,
    IronGolem,
}

pub fn spawn_obstruction(entity: &Entity) -> Option<SpawnObstruction> {
    let Behavior::Mob(mob) = &entity.behavior else {
        return None;
    };
    Some(match &mob.kind {
        MobKind::Aquatic(Aquatic::Squid(_) | Aquatic::Dolphin(_) | Aquatic::Fish(_))
        | MobKind::Guardian(_)
        | MobKind::Nautilus(_)
        | MobKind::Axolotl(_)
        | MobKind::Nether(Nether::Strider(_)) => SpawnObstruction::Entities,
        MobKind::Zombie(zombie) if zombie.drowned() => SpawnObstruction::Entities,
        // F&F's `BarnacleEntity.checkSpawnObstruction`: other entities only, as a water mob's.
        MobKind::Fnf(fnf) if fnf.is_barnacle() => SpawnObstruction::Entities,
        MobKind::Fauna(Fauna::Ocelot(_)) => SpawnObstruction::Ocelot,
        MobKind::Hostile(Hostile::Warden(_)) => SpawnObstruction::Warden,
        MobKind::Golem(Golem::Iron(_)) => SpawnObstruction::IronGolem,
        _ if is_ravager(entity) => SpawnObstruction::Liquid,
        _ => SpawnObstruction::LiquidAndEntities,
    })
}
