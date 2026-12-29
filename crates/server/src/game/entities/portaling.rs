use calcite_data::BlockState;

use super::entity::{Behavior, Entity};
use super::flying::alive;
use super::tick::Effect;
use crate::game::aether_travel::through_portal;
use crate::game::play::Relatives;
use crate::game::entity_portals::{Departure, Portaled, destination};
use crate::game::portal_process::{PortalUse, advance, set_inside};
use crate::world::blocks::Pos;
use crate::world::portal_exit::Traveler;
use crate::world::portal_kind::{END, OVERWORLD, PortalKind, portal_kind};
use crate::world::{Level, World};

const DIMENSION_CHANGING_DELAY: i32 = 300;
const PROJECTILE_CHANGING_DELAY: i32 = 2;
const PLAYER_CHANGING_DELAY: i32 = 10;
const VEHICLE_CHANGING_DELAY: i32 = 10;

#[derive(Clone, Copy, Default)]
pub struct Riders {
    pub player_first: bool,
    pub uncredited_player: bool,
}

impl Riders {
    fn can_teleport(self, from: &str, to: &str) -> bool {
        !(from == END && to == OVERWORLD && self.uncredited_player)
    }
}

impl Entity {
    pub fn can_use_portal(&self) -> bool {
        if matches!(&self.behavior, Behavior::Projectile(projectile) if projectile.throwable.thrown()) {
            return true;
        }
        let refused = matches!(self.behavior, Behavior::Hook(_)) || super::mob::dragon::is_dragon(self) || super::mob::is_wither(self);
        let sleeping = matches!(self.behavior, Behavior::Mob(_)) && super::mob_sleep::is_sleeping(self);
        !refused && self.vehicle.is_none() && alive(self) && !sleeping && !super::mob::creaking_heart_bound(self)
    }

    pub fn portal_inside(&mut self, (pos, cursor): (Pos, Pos), state: BlockState, level: &Level, effects: &mut Vec<Effect>) {
        if !self.can_use_portal() {
            return;
        }
        match portal_kind(state) {
            Some(PortalKind::Eternal) if !self.passengers.is_empty() => {}
            Some(kind @ (PortalKind::Eternal | PortalKind::Nether | PortalKind::Aether | PortalKind::End)) => self.set_as_inside_portal(kind, pos),
            Some(kind @ PortalKind::Gateway) if level.gateway_open(pos) => {
                self.set_as_inside_portal(kind, pos);
                effects.push(Effect::GatewayCooldown(pos, cursor));
            }
            Some(PortalKind::Gateway) | None => {}
        }
    }

    pub(in crate::game) fn dimension_changing_delay(&self) -> i32 {
        match self.behavior {
            Behavior::Projectile(_) | Behavior::Arrow(_) | Behavior::Hook(_) => PROJECTILE_CHANGING_DELAY,
            Behavior::Boat(_) | Behavior::Minecart(_) | Behavior::Aircraft(_) => VEHICLE_CHANGING_DELAY,
            _ if self.riders.player_first => PLAYER_CHANGING_DELAY,
            _ => DIMENSION_CHANGING_DELAY,
        }
    }

    fn set_as_inside_portal(&mut self, kind: PortalKind, pos: Pos) {
        if self.portal_cooldown > 0 {
            self.portal_cooldown = self.dimension_changing_delay();
            return;
        }
        set_inside(&mut self.portal, kind, pos);
    }

    pub fn awaits_portal(&self) -> bool {
        self.portal.is_some() || self.portal_cooldown > 0
    }

    pub fn handle_portal(&mut self, world: &mut World, level: usize, effects: &mut Vec<Effect>) -> Option<usize> {
        if self.portal_cooldown > 0 {
            self.portal_cooldown -= 1;
        }
        let allowed = self.can_use_portal();
        let used = advance(&mut self.portal, allowed, |_| 0)?;
        self.portal_cooldown = self.dimension_changing_delay();
        self.use_portal(world, level, used, effects)
    }

    fn use_portal(&mut self, world: &mut World, level: usize, used: PortalUse, effects: &mut Vec<Effect>) -> Option<usize> {
        let centers_forward = matches!(self.behavior, Behavior::Mob(_) | Behavior::Boat(_) | Behavior::Minecart(_) | Behavior::Aircraft(_));
        let traveler = Traveler { position: self.body.position, entry: used.entry, size: self.size(), spectator: false, centers_forward };
        let mut destination = destination(world, level, &traveler, used, super::pearls::is_pearl(self))?;
        if used.kind.turns_traveler() {
            let crossing = &mut destination.crossing;
            let (rotation, delta) = through_portal(self.body.rotation, self.body.delta, crossing.rotation[0]);
            (crossing.rotation, crossing.relatives, crossing.delta) = (rotation, Relatives::NONE, Some(delta));
        }
        let crossing = destination.crossing;
        if crossing.level != level && !self.riders.can_teleport(&world.levels[level].name, &world.levels[crossing.level].name) {
            return None;
        }
        if self.removed {
            return None;
        }
        if crossing.level == level {
            self.body.teleport_to(crossing.position, crossing.rotation, crossing.relatives);
            self.old_position = Some(self.body.position);
            super::tnt::note_teleport(self);
            effects.push(Effect::Portaled(Box::new(Portaled::Within(self.teleport_packet()))));
            return None;
        }
        let tag = self.save_alone()?;
        let place = (self.body.position, self.body.rotation);
        self.removed = true;
        effects.push(Effect::Portaled(Box::new(Portaled::Across(Departure { destination, tag, place }))));
        Some(crossing.level)
    }
}
