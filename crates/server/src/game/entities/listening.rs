use std::collections::HashMap;

use calcite_data::GameEvent;

use super::Entities;
use super::entity::Entity;

const JUKEBOX_PLAY: &str = "minecraft:jukebox_play";
const ALLAY_LISTENERS: [EntityListener; 2] = [EntityListener::AllayVibration, EntityListener::AllayJukebox];
const WARDEN_LISTENERS: [EntityListener; 1] = [EntityListener::WardenVibration];
const CRAB_LISTENERS: [EntityListener; 1] = [EntityListener::CrabJukebox];

type Section = (i32, i32, i32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntityListener {
    AllayVibration,
    AllayJukebox,
    WardenVibration,
    /// Friends & Foes' crab, which dances to jukeboxes.
    CrabJukebox,
}

impl EntityListener {
    pub fn radius(self) -> i32 {
        match self {
            EntityListener::AllayVibration => super::mob::ALLAY_VIBRATION_RADIUS,
            EntityListener::AllayJukebox | EntityListener::CrabJukebox => GameEvent::named(JUKEBOX_PLAY).notification_radius(),
            EntityListener::WardenVibration => super::mob::WARDEN_VIBRATION_RADIUS,
        }
    }
}

#[derive(Default)]
pub struct Listening {
    sections: HashMap<Section, Vec<(i32, EntityListener)>>,
    registered: HashMap<i32, Section>,
    announced: Option<Vec<(i32, i32)>>,
}

fn listeners_of(entity: &Entity) -> &'static [EntityListener] {
    if super::mob::is_allay(entity) {
        &ALLAY_LISTENERS
    } else if super::mob::is_warden(entity) {
        &WARDEN_LISTENERS
    } else if super::mob::is_crab(entity) {
        &CRAB_LISTENERS
    } else {
        &[]
    }
}

pub fn listener_offset(entity: &Entity) -> f32 {
    entity.definition().eye_height
}

pub fn listener_position(entity: &Entity) -> [f64; 3] {
    let [x, y, z] = entity.body.position;
    [x, y + f64::from(listener_offset(entity)), z]
}

fn section_of(position: [f64; 3]) -> Section {
    let [x, y, z] = position.map(|axis| (axis.floor() as i32) >> 4);
    (x, y, z)
}

impl Listening {
    fn place(&mut self, entity: &Entity) {
        let listeners = listeners_of(entity);
        if listeners.is_empty() {
            return;
        }
        let section = section_of(listener_position(entity));
        if self.registered.get(&entity.id) == Some(&section) {
            return;
        }
        self.remove(entity.id);
        self.registered.insert(entity.id, section);
        let listed = self.sections.entry(section).or_default();
        listed.extend(listeners.iter().map(|&listener| (entity.id, listener)));
        if let Some(announced) = &mut self.announced {
            announced.extend(listeners.iter().map(|listener| (entity.id, listener.radius())));
        }
    }

    fn remove(&mut self, id: i32) {
        let Some(section) = self.registered.remove(&id) else {
            return;
        };
        if let Some(listed) = self.sections.get_mut(&section) {
            listed.retain(|&(listener, _)| listener != id);
            if listed.is_empty() {
                self.sections.remove(&section);
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.registered.is_empty()
    }

    pub fn in_section(&self, x: i32, y: i32, z: i32) -> &[(i32, EntityListener)] {
        self.sections.get(&(x, y, z)).map_or(&[], Vec::as_slice)
    }
}

impl Entities {
    pub(super) fn listen(&mut self, id: i32) {
        if let Some(entity) = self.members.get(&id) {
            self.listening.place(entity);
        }
    }

    pub(super) fn stop_listening(&mut self, id: i32) {
        self.listening.remove(id);
    }

    pub fn listening(&self) -> &Listening {
        &self.listening
    }

    pub fn watch_listeners(&mut self, watched: bool) {
        if watched != self.listening.announced.is_some() {
            self.listening.announced = watched.then(Vec::new);
        }
    }

    pub fn take_announced_listeners(&mut self) -> Vec<(i32, i32)> {
        self.listening.announced.as_mut().map(std::mem::take).unwrap_or_default()
    }
}
