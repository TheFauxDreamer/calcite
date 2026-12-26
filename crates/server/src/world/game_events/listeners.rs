use std::collections::HashMap;

use super::super::block_entities::type_name;
use super::super::blocks::Pos;

const SENSOR: &str = "minecraft:sculk_sensor";
const CALIBRATED_SENSOR: &str = "minecraft:calibrated_sculk_sensor";
const SENSOR_RADIUS: i32 = 8;
const CALIBRATED_RADIUS: i32 = 16;
const SHRIEKER: &str = "minecraft:sculk_shrieker";
const SHRIEKER_RADIUS: i32 = 8;
const CATALYST: &str = "minecraft:sculk_catalyst";
const CATALYST_RADIUS: i32 = 8;
const ICESTONE: &str = "aether:icestone";
const ICESTONE_RADIUS: i32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ListenerKind {
    Sensor,
    CalibratedSensor,
    Shrieker,
    Catalyst,
    Icestone,
}

impl ListenerKind {
    pub(super) fn of(kind: u16) -> Option<ListenerKind> {
        match type_name(kind) {
            SENSOR => Some(ListenerKind::Sensor),
            CALIBRATED_SENSOR => Some(ListenerKind::CalibratedSensor),
            SHRIEKER => Some(ListenerKind::Shrieker),
            CATALYST => Some(ListenerKind::Catalyst),
            ICESTONE => Some(ListenerKind::Icestone),
            _ => None,
        }
    }

    pub(super) fn by_distance(self) -> bool {
        self == ListenerKind::Catalyst
    }

    pub(super) fn radius(self) -> i32 {
        match self {
            ListenerKind::Sensor => SENSOR_RADIUS,
            ListenerKind::CalibratedSensor => CALIBRATED_RADIUS,
            ListenerKind::Shrieker => SHRIEKER_RADIUS,
            ListenerKind::Catalyst => CATALYST_RADIUS,
            ListenerKind::Icestone => ICESTONE_RADIUS,
        }
    }
}

#[derive(Default)]
pub struct GameListeners {
    sections: HashMap<(i32, i32, i32), Vec<(Pos, ListenerKind)>>,
    announced: Option<Vec<(Pos, i32)>>,
}

fn section_of([x, y, z]: Pos) -> (i32, i32, i32) {
    (x >> 4, y >> 4, z >> 4)
}

impl GameListeners {
    pub(in crate::world) fn bind(&mut self, pos: Pos, kind: u16) {
        let Some(listener) = ListenerKind::of(kind) else {
            self.unbind(pos);
            return;
        };
        let section = self.sections.entry(section_of(pos)).or_default();
        if !section.iter().any(|&(at, _)| at == pos) {
            section.push((pos, listener));
        }
    }

    pub(in crate::world) fn announce(&mut self, pos: Pos, kind: u16) {
        if let (Some(announced), Some(listener)) = (&mut self.announced, ListenerKind::of(kind)) {
            announced.push((pos, listener.radius()));
        }
    }

    pub(in crate::world) fn watch(&mut self, watched: bool) {
        if watched != self.announced.is_some() {
            self.announced = watched.then(Vec::new);
        }
    }

    pub(in crate::world) fn take_announced(&mut self) -> Vec<(Pos, i32)> {
        self.announced.as_mut().map(std::mem::take).unwrap_or_default()
    }

    pub(in crate::world) fn unbind(&mut self, pos: Pos) {
        let key = section_of(pos);
        if let Some(section) = self.sections.get_mut(&key) {
            section.retain(|&(at, _)| at != pos);
            if section.is_empty() {
                self.sections.remove(&key);
            }
        }
    }

    pub(super) fn in_section(&self, x: i32, y: i32, z: i32) -> &[(Pos, ListenerKind)] {
        self.sections.get(&(x, y, z)).map_or(&[], Vec::as_slice)
    }
}
