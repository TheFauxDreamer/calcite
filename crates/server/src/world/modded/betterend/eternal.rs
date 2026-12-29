//! The eternal portal ritual (`EternalRitual`, `EternalPedestal`): six pedestals with a key each around a frame of runed
//! flavolite open a portal in it, and one at the other end.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use calcite_data::{BlockState, Direction, particle_id};
use calcite_nbt::{Compound, Tag};
use calcite_protocol::write_varint;

use super::events::EndEvent;
use super::pedestal::{HAS_LIGHT, Ritual};
use super::portal::{ACTIVE, END_PORTAL, ETERNAL_FRAME, FRAME_PLACES, PORTAL_PLACES, across, portal_id, portal_state};
use super::state;
use super::super::super::World;
use super::super::super::block_entities::{Data, bool_or};
use super::super::super::blocks::{Pos, UPDATE_ALL};
use super::super::super::interaction::{is_true, with_bool};
use super::super::super::portal::{X, Z, axis_name, portal_axis};
use super::super::super::portal_kind::{END, OVERWORLD};
use crate::modded::aircraft::item_name;
use crate::modded::betterend::portals;

const ETERNAL_PEDESTAL: &str = "betterend:eternal_pedestal";
const RUNED_FLAVOLITE: &str = "betterend:flavolite_runed";
/// `PEDESTAL_POSITIONS`, in the order Java's set of them has.
const PEDESTALS: [[i32; 2]; 6] = [[-6, 0], [6, 0], [-4, -5], [-4, 5], [4, -5], [4, 5]];
const MAX_PORTAL_BLOCKS: usize = 64;
const PORTAL_SOUND: &str = "minecraft:block.end_portal.spawn";
const PORTAL_VOLUME: f32 = 16.0;
const CENTER: &str = "center";
const AXIS: &str = "axis";
const RITUAL_ACTIVE: &str = "active";
const TARGET: &str = "key_item";
const EXIT: &str = "exit";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EternalRitual {
    center: Option<Pos>,
    axis: Option<usize>,
    active: bool,
    will_activate: bool,
    exit: Option<Pos>,
    target: Option<String>,
}

/// The six pedestals of a ritual share it, until they are loaded again.
#[derive(Clone, Debug)]
pub struct SharedRitual(Arc<Mutex<EternalRitual>>);

impl PartialEq for SharedRitual {
    fn eq(&self, other: &SharedRitual) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || *self.lock() == *other.lock()
    }
}

fn stored_pos(tag: &Compound, key: &str) -> Option<Pos> {
    match tag.get(key)? {
        Tag::IntArray(values) => values.as_slice().try_into().ok(),
        _ => None,
    }
}

fn stored_text<'a>(tag: &'a Compound, key: &str) -> Option<&'a str> {
    match tag.get(key)? {
        Tag::String(text) => Some(text),
        _ => None,
    }
}

impl SharedRitual {
    fn new(ritual: EternalRitual) -> SharedRitual {
        SharedRitual(Arc::new(Mutex::new(ritual)))
    }

    fn lock(&self) -> MutexGuard<'_, EternalRitual> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn load(tag: &Compound) -> SharedRitual {
        SharedRitual::new(EternalRitual {
            center: stored_pos(tag, CENTER),
            axis: match stored_text(tag, AXIS) {
                Some("x") => Some(X),
                Some("z") => Some(Z),
                _ => None,
            },
            active: bool_or(tag, RITUAL_ACTIVE, false),
            will_activate: false,
            exit: tag.get(EXIT).map(|_| stored_pos(tag, EXIT).unwrap_or_default()),
            target: stored_text(tag, TARGET).map(str::to_owned),
        })
    }

    pub fn save(&self) -> Compound {
        let ritual = self.lock();
        let mut tag = Compound::new();
        let mut keep = |key: &str, value: Option<Tag>| {
            if let Some(value) = value {
                tag.insert(key.to_owned(), value);
            }
        };
        keep(CENTER, ritual.center.map(|pos| Tag::IntArray(pos.to_vec())));
        keep(AXIS, ritual.axis.map(|axis| Tag::String(axis_name(axis).to_owned())));
        keep(RITUAL_ACTIVE, Some(Tag::Byte(i8::from(ritual.active))));
        keep(TARGET, ritual.target.clone().map(Tag::String));
        keep(EXIT, ritual.exit.map(|pos| Tag::IntArray(pos.to_vec())));
        tag
    }

    /// `EternalRitual.equals`, for two in the same level.
    fn same_place(&self, other: &SharedRitual) -> bool {
        if Arc::ptr_eq(&self.0, &other.0) {
            return true;
        }
        let own = { let own = self.lock(); (own.center, own.exit) };
        let other = other.lock();
        own == (other.center, other.exit)
    }

    /// The middle of its portal's lowest row, and the axis from one row of pedestals to the other.
    fn place(&self) -> Option<(Pos, usize)> {
        let ritual = self.lock();
        ritual.center.zip(ritual.axis)
    }
}

/// The directions a ritual's pedestals are placed along.
fn pedestal_axes(axis: usize) -> [Direction; 2] {
    if axis == X { [Direction::East, Direction::North] } else { [Direction::South, Direction::East] }
}

fn moved(pos: Pos, direction: Direction, distance: i32) -> Pos {
    let step = direction.offset();
    [0, 1, 2].map(|axis| pos[axis] + step[axis] * distance)
}

fn pedestals(center: Pos, axis: usize) -> [Pos; 6] {
    let [along, aside] = pedestal_axes(axis);
    PEDESTALS.map(|[x, y]| moved(moved(center, along, x), aside, y))
}

/// `instanceof RunedFlavolite`.
pub fn is_runed_flavolite(state: BlockState) -> bool {
    matches!(state.block().name(), RUNED_FLAVOLITE | ETERNAL_FRAME)
}

/// A frame block of a lit portal.
pub fn is_active_frame(state: BlockState) -> bool {
    is_runed_flavolite(state) && is_true(state, ACTIVE)
}

fn is_active_portal(state: BlockState) -> bool {
    state.block().name() == END_PORTAL && portal_axis(state).is_some()
}

impl World {
    /// The eternal pedestal at `pos`: whether there is one, and its ritual.
    fn eternal_pedestal(&mut self, level: usize, pos: Pos) -> Option<Option<SharedRitual>> {
        self.block_state_loading(level, pos);
        match self.levels[level].block_entity_mut(pos).map(|entity| &entity.data) {
            Some(Data::Pedestal(pedestal)) => match &pedestal.ritual {
                Ritual::Eternal(ritual) => Some(ritual.clone()),
                _ => None,
            },
            _ => None,
        }
    }

    fn link_ritual(&mut self, level: usize, pos: Pos, ritual: Option<SharedRitual>) {
        if let Some(Data::Pedestal(pedestal)) = self.levels[level].block_entity_mut(pos).map(|entity| &mut entity.data) {
            pedestal.ritual = Ritual::Eternal(ritual);
        }
        self.levels[level].mark_block_entity_unsaved(pos);
    }

    /// `EternalPedestal.checkRitual`, after a player put something on the pedestal or took it off.
    pub fn check_eternal_ritual(&mut self, level: usize, pos: Pos, player: (u128, [f64; 3])) {
        let Some(ritual) = self.eternal_pedestal(level, pos) else {
            return;
        };
        let item = self.levels[level].pedestal(pos).and_then(|pedestal| pedestal.item().map(|stack| stack.item));
        let lit = |state: BlockState, on: bool| with_bool(with_bool(state, ACTIVE, on), HAS_LIGHT, on);
        let state = self.levels[level].block(pos);
        let Some(item) = item else {
            if let Some(ritual) = ritual.filter(|ritual| ritual.lock().active) {
                let target = ritual.lock().target.clone();
                self.disable_portal(level, &ritual, portals::id_by_world(target.as_deref().unwrap_or(OVERWORLD)));
            }
            self.levels[level].set_block(pos, lit(state, false), UPDATE_ALL);
            return;
        };
        if !portals::opens_portals(item_name(item)) {
            return;
        }
        self.levels[level].set_block(pos, lit(state, true), UPDATE_ALL);
        let ritual = match ritual.filter(|ritual| ritual.lock().center.is_some()) {
            Some(ritual) => ritual,
            None => {
                let found = self.configured_ritual(level, pos).map(SharedRitual::new);
                self.link_ritual(level, pos, found.clone());
                let Some(found) = found else {
                    return;
                };
                found
            }
        };
        self.check_eternal_structure(level, &ritual, player);
    }

    /// `EternalRitual.configure`: where the ritual this pedestal could be part of has its middle.
    fn configured_ritual(&mut self, level: usize, pos: Pos) -> Option<EternalRitual> {
        use Direction::{East, North, South, West};
        let found = |center: Pos, axis: usize| Some(EternalRitual { center: Some(center), axis: Some(axis), ..EternalRitual::default() });
        let mut has = |pos: Pos| self.block_state_loading(level, pos).block().name() == ETERNAL_PEDESTAL;
        for (towards, axis) in [(East, X), (West, X), (South, Z), (North, Z)] {
            if has(moved(pos, towards, 12)) {
                return found(moved(pos, towards, 6), axis);
            }
        }
        for (towards, axis) in [(North, X), (South, X), (East, Z), (West, Z)] {
            let (ahead, back) = if axis == X { (East, West) } else { (South, North) };
            let opposite = moved(pos, towards, 10);
            if has(opposite) {
                let side = if has(moved(opposite, ahead, 8)) { ahead } else { back };
                return found(moved(moved(pos, towards, 5), side, 4), axis);
            }
        }
        None
    }

    /// `EternalRitual.checkFrame`.
    fn eternal_frame_complete(&mut self, level: usize, center: Pos, axis: usize) -> bool {
        across(moved(center, Direction::Down, 1), axis, &FRAME_PLACES).all(|pos| is_runed_flavolite(self.block_state_loading(level, pos)))
    }

    /// `EternalRitual.checkStructure`.
    fn check_eternal_structure(&mut self, level: usize, ritual: &SharedRitual, player: (u128, [f64; 3])) {
        let Some((center, axis)) = ritual.place() else {
            return;
        };
        let mut valid = self.eternal_frame_complete(level, center, axis);
        let mut key = None;
        for pos in pedestals(center, axis) {
            valid &= self.eternal_pedestal_active(level, pos, ritual);
            if valid {
                let item = self.levels[level].pedestal(pos).and_then(|pedestal| pedestal.item()).map(|stack| stack.item);
                match key {
                    None => key = Some(item),
                    Some(key) if key != item => valid = false,
                    Some(_) => {}
                }
            }
        }
        if let Some(key) = key.filter(|_| valid) {
            self.light_eternal_portal(level, ritual, key.map_or("minecraft:air", item_name), player.1);
            self.levels[level].end_event(EndEvent::PortalOn(player.0));
        }
    }

    /// `EternalRitual.isActive(pos)`, which makes the pedestal part of this ritual.
    fn eternal_pedestal_active(&mut self, level: usize, pos: Pos, ritual: &SharedRitual) -> bool {
        let state = self.block_state_loading(level, pos);
        if state.block().name() != ETERNAL_PEDESTAL {
            return false;
        }
        if let Some(own) = self.eternal_pedestal(level, pos)
            && own.is_none_or(|own| !own.same_place(ritual))
        {
            self.link_ritual(level, pos, Some(ritual.clone()));
        }
        is_true(state, ACTIVE)
    }

    /// `EternalRitual.getTargetWorld`.
    fn eternal_target(&self, level: usize, portal: usize) -> usize {
        if self.levels[level].name == END { portals::level(self, portal) } else { self.level_index(END).unwrap_or(level) }
    }

    /// `EternalRitual.activatePortal(player, keyItem)`.
    fn light_eternal_portal(&mut self, level: usize, ritual: &SharedRitual, key: &str, player: [f64; 3]) {
        let Some((center, axis)) = ritual.place().filter(|_| !ritual.lock().active) else {
            return;
        };
        ritual.lock().will_activate = true;
        self.update_eternal_pedestals(level, ritual);
        let portal = portals::id_by_item(key);
        let target = self.eternal_target(level, portal);
        let name = self.levels[target].name.clone();
        let (exit, known) = { let ritual = ritual.lock(); (ritual.exit, ritual.target.as_deref() == Some(&*name)) };
        match exit {
            None => self.open_eternal_exit(level, ritual, (target, portal), player),
            Some(exit) => {
                if !known {
                    self.open_eternal_exit(level, ritual, (target, portal), player);
                } else if !self.eternal_frame_complete(target, exit, axis) {
                    self.build_eternal_portal(target, exit, axis, portal);
                }
                let exit = ritual.lock().exit.unwrap_or(exit);
                self.fill_eternal_frame(target, exit, axis, portal);
            }
        }
        self.fill_eternal_frame(level, center, axis, portal);
        self.eternal_portal_effects(level, center, axis);
        { let mut ritual = ritual.lock(); (ritual.will_activate, ritual.active) = (false, true); }
        self.update_eternal_pedestals(level, ritual);
        self.levels[target].update_light();
        self.levels[level].update_light();
    }

    /// `EternalRitual.initPortal`: a portal that is already there stays unknown to the ritual.
    fn open_eternal_exit(&mut self, level: usize, ritual: &SharedRitual, (target, portal): (usize, usize), player: [f64; 3]) {
        let Some((center, axis)) = ritual.place() else {
            return;
        };
        ritual.lock().target = Some(self.levels[target].name.to_string());
        if self.find_eternal_portal(target, center).is_none() {
            let start = self.eternal_start(level, target, player);
            if let Some(built) = self.create_eternal_portal(target, start, axis, portal) {
                ritual.lock().exit = Some(built);
            }
        }
    }

    /// `EternalRitual.activatePortal(world, center, portalId)`.
    fn fill_eternal_frame(&mut self, level: usize, center: Pos, axis: usize, portal: usize) {
        for pos in across(moved(center, Direction::Down, 1), axis, &FRAME_PLACES) {
            let there = self.block_state_loading(level, pos);
            if there.block().property(ACTIVE).is_some() && !is_true(there, ACTIVE) {
                self.levels[level].set_block(pos, with_bool(state(ETERNAL_FRAME), ACTIVE, true), UPDATE_ALL);
            }
        }
        let filling = portal_state(if axis == X { Z } else { X }, portal);
        let mut block_particle = Vec::new();
        write_varint(&mut block_particle, particle_id("minecraft:block"));
        write_varint(&mut block_particle, i32::from(filling.id()));
        for pos in across(center, axis, &PORTAL_PLACES) {
            if self.block_state_loading(level, pos).block() == filling.block() {
                continue;
            }
            self.levels[level].set_block(pos, filling, UPDATE_ALL);
            let position = pos.map(|value| f64::from(value) + 0.5);
            for (particle, speed) in [(block_particle.clone(), 0.1), (simple("minecraft:reverse_portal"), 0.3)] {
                self.levels[level].end_event(EndEvent::Particles { particle, position, spread: [0.5; 3], speed, count: 10 });
            }
        }
    }

    /// `EternalRitual.doEffects`.
    fn eternal_portal_effects(&mut self, level: usize, center: Pos, axis: usize) {
        let level = &mut self.levels[level];
        for [x, y, z] in pedestals(center, axis) {
            let position = [f64::from(x) + 0.5, f64::from(y) + 1.5, f64::from(z) + 0.5];
            for (particle, speed) in [("minecraft:portal", 1.0), ("minecraft:reverse_portal", 0.3)] {
                level.end_event(EndEvent::Particles { particle: simple(particle), position, spread: [0.0; 3], speed, count: 20 });
            }
        }
        level.end_event(EndEvent::Sound { name: PORTAL_SOUND, pos: center, volume: PORTAL_VOLUME });
    }

    /// `EternalRitual.updateActiveStateOnPedestals`.
    fn update_eternal_pedestals(&mut self, level: usize, ritual: &SharedRitual) {
        let Some((center, axis)) = ritual.place() else {
            return;
        };
        let (active, will_activate) = { let ritual = ritual.lock(); (ritual.active, ritual.will_activate) };
        for pos in pedestals(center, axis) {
            match self.eternal_pedestal(level, pos) {
                Some(Some(own)) => {
                    { let mut own = own.lock(); (own.active, own.will_activate) = (active, will_activate); }
                    self.levels[level].mark_block_entity_unsaved(pos);
                }
                Some(None) => self.link_ritual(level, pos, Some(ritual.clone())),
                None => {}
            }
        }
        self.levels[level].end_event(EndEvent::Ritual { center, axis, active, will_activate });
    }

    /// `EternalRitual.disablePortal`.
    fn disable_portal(&mut self, level: usize, ritual: &SharedRitual, portal: usize) {
        let (active, exit) = { let ritual = ritual.lock(); (ritual.active, ritual.exit) };
        let Some((center, _)) = ritual.place().filter(|_| active) else {
            return;
        };
        if let Some(exit) = exit {
            let target = self.eternal_target(level, portal);
            self.remove_eternal_portal((target, exit), level, ritual);
        }
        self.remove_eternal_portal((level, center), level, ritual);
    }

    /// `EternalRitual.removePortal`.
    fn remove_eternal_portal(&mut self, (at, center): (usize, Pos), home: usize, ritual: &SharedRitual) {
        let Some((_, axis)) = ritual.place() else {
            return;
        };
        for pos in across(moved(center, Direction::Down, 1), axis, &FRAME_PLACES) {
            let there = self.block_state_loading(at, pos);
            if there.block().name() == ETERNAL_FRAME && is_true(there, ACTIVE) {
                self.levels[at].set_block(pos, with_bool(there, ACTIVE, false), UPDATE_ALL);
            }
        }
        for pos in across(center, axis, &PORTAL_PLACES) {
            if self.block_state_loading(at, pos).block().name() == END_PORTAL {
                self.levels[at].remove_block(pos);
            }
        }
        ritual.lock().active = false;
        self.update_eternal_pedestals(home, ritual);
    }

    /// `RunedFlavolite.affectNeighborsAfterRemoval` for a frame that was active.
    pub fn eternal_frame_broken(&mut self, level: usize, pos: Pos) {
        for direction in [Direction::Down, Direction::Up, Direction::North, Direction::South, Direction::West, Direction::East] {
            self.break_eternal_portal(level, direction.relative(pos), direction);
        }
    }

    /// `EternalRitual.breakPortalAt`.
    fn break_eternal_portal(&mut self, level: usize, pos: Pos, from_frame: Direction) {
        let start = self.block_state_loading(level, pos);
        let Some(axis) = portal_axis(start).filter(|_| is_active_portal(start)) else {
            return;
        };
        if from_frame.offset()[1] == 0 && from_frame.offset()[axis] == 0 {
            return;
        }
        let side = if axis == X { Direction::East } else { Direction::South };
        let in_plane = [Direction::Up, Direction::Down, side, side.opposite()];
        let mut portal = vec![pos];
        let mut next = 0;
        while next < portal.len() && portal.len() < MAX_PORTAL_BLOCKS {
            let from = portal[next];
            next += 1;
            for beside in in_plane.map(|direction| direction.relative(from)) {
                if is_active_portal(self.block_state_loading(level, beside)) && !portal.contains(&beside) {
                    portal.push(beside);
                }
            }
        }
        let lowest = portal.iter().map(|pos| pos[1]).min().unwrap_or(pos[1]);
        let mut row: Vec<Pos> = portal.iter().copied().filter(|pos| pos[1] == lowest).collect();
        row.sort_by_key(|pos| pos[axis]);
        let center = row[row.len() / 2];
        if let Some(ritual) = self.eternal_ritual_around(level, center, if axis == Z { X } else { Z }) {
            self.disable_portal(level, &ritual, portal_id(start));
        }
        for pos in portal {
            if is_active_portal(self.block_state_loading(level, pos)) {
                self.levels[level].remove_block(pos);
            }
            for beside in in_plane.map(|direction| direction.relative(pos)) {
                let frame = self.block_state_loading(level, beside);
                if is_active_frame(frame) {
                    self.levels[level].set_block(beside, with_bool(frame, ACTIVE, false), UPDATE_ALL);
                }
            }
        }
    }

    /// `EternalRitual.findRitualAround`.
    fn eternal_ritual_around(&mut self, level: usize, center: Pos, axis: usize) -> Option<SharedRitual> {
        pedestals(center, axis).into_iter().find_map(|pos| {
            let ritual = self.eternal_pedestal(level, pos)??;
            let lit = { let ritual = ritual.lock(); ritual.active && ritual.center == Some(center) };
            lit.then_some(ritual)
        })
    }
}

fn simple(name: &str) -> Vec<u8> {
    let mut particle = Vec::new();
    write_varint(&mut particle, particle_id(name));
    particle
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ritual_survives_saving() {
        let ritual = EternalRitual { center: Some([1, -2, 3]), axis: Some(Z), active: true, will_activate: false, exit: Some([4, 5, 6]), target: Some(OVERWORLD.to_owned()) };
        let shared = SharedRitual::new(ritual);
        assert_eq!(SharedRitual::load(&shared.save()), shared);
        let empty = SharedRitual::new(EternalRitual::default());
        assert_eq!(SharedRitual::load(&empty.save()), empty);
    }
}
