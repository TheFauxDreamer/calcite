use super::entity::{Behavior, Entity};
use super::projectile::{Throwable, redirectable};

pub fn pickable(entity: &Entity) -> bool {
    if entity.removed {
        return false;
    }
    match &entity.behavior {
        Behavior::Mob(_) => super::mob::armor_stand(entity).is_none_or(|stand| !stand.marker()) && !super::mob::dragon::is_dragon(entity) && !super::mob::aether::out_of_reach(entity),
        Behavior::Falling(_) | Behavior::Tnt(_) | Behavior::Crystal | Behavior::Boat(_) | Behavior::Minecart(_) | Behavior::Aircraft(_) | Behavior::Frame(_) | Behavior::Painting(_) | Behavior::Knot(_) | Behavior::Cushion(_) | Behavior::Interaction(_) | Behavior::Chair => true,
        Behavior::Projectile(projectile) if projectile.bullet.is_some() || projectile.throwable.struck_by_hand() => true,
        Behavior::Projectile(_) | Behavior::Arrow(_) | Behavior::Hook(_) => redirectable(entity.kind),
        Behavior::Item(_) | Behavior::Orb(_) | Behavior::Cloud(_) | Behavior::Lightning(_) | Behavior::Eye(_) | Behavior::Marker | Behavior::Limb(_) | Behavior::Display(_) | Behavior::Fangs(_) | Behavior::ItemSpawner(_) | Behavior::Fnf(_) | Behavior::Seat => false,
        Behavior::Aether(aether) => aether.pickable(),
    }
}

pub fn attackable(entity: &Entity) -> bool {
    match &entity.behavior {
        Behavior::Item(_) | Behavior::Orb(_) | Behavior::Falling(_) | Behavior::Eye(_) => false,
        Behavior::Aether(aether) => aether.attackable(),
        Behavior::Projectile(projectile) => projectile.throwable != Throwable::FireworkRocket,
        Behavior::Arrow(_) => redirectable(entity.kind),
        _ => true,
    }
}

pub fn collidable(entity: &Entity) -> bool {
    matches!(entity.behavior, Behavior::Boat(_) | Behavior::Aircraft(_))
}
