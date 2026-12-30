use super::box_slots::NO_SLOT;
use super::entity::Entity;
use super::pushing::Pushee;
use super::tick::Sighting;
use super::{Entities, mob};
use crate::game::Game;
use crate::physics::Aabb;

impl Entities {
    fn is_touched(&self, id: i32, area: &Aabb, players: &[Pushee]) -> bool {
        let mut touched = false;
        self.sections.visit(area, |section, group, ids, slots, index| {
            let accessible = self.section_reaches(group, ids, slots, area) && self.accessible_section(section);
            self.each_candidate((section, group), (ids, slots), index, area, |at| {
                touched |= if slots[at] == NO_SLOT {
                    players.iter().any(|player| player.id == ids[at] && player.area.intersects(area))
                } else {
                    accessible && ids[at] != id && self.reaches(ids[at], slots[at], area)
                };
            });
        });
        touched
    }

    fn change_in_place(&mut self, id: i32, act: impl FnOnce(&mut Entity)) {
        if let Some(entity) = self.members.get_mut(&id) {
            act(entity);
            entity.own_parts = None;
            self.reaches.renew_facts(entity);
        }
    }
}

impl Game {
    pub(super) fn tick_mob_in_place(&mut self, level: usize, id: i32, sighting: &mut Sighting) -> bool {
        let world = &self.shared.world;
        let Some(pause) = self.entities[level].unmoved_mut(id).and_then(|entity| mob::may_stand_still(entity, (world, level))) else {
            return false;
        };
        if self.entities[level].collidables() && !self.entity_colliders(level, id).is_empty() {
            return false;
        }
        let onlookers = self.sight(level, sighting);
        let Game { entities, shared, .. } = self;
        let store = &mut entities[level];
        if store.is_touched(id, &pause.area, &onlookers.pushees) {
            return false;
        }
        let scene = mob::Scene { store: &*store, world: &shared.world, level, players: &onlookers.glimpses };
        let Some(calm) = scene.store.get(id).and_then(|entity| mob::stays_calm(entity, scene, pause)) else {
            return false;
        };
        store.change_in_place(id, |entity| mob::stand_still(entity, (&shared.world, level), calm));
        self.apply_tracking_changes(level);
        true
    }
}
