//! Where Better End's portals lead and how one is built at the other end (`PortalBuilder` and `EndPortalBlock`).

use calcite_data::{BlockState, Direction};

use super::super::super::World;
use super::super::super::blocks::{Pos, UPDATE_ALL};
use super::super::super::chunk_map::KINDS;
use super::super::super::interaction::{clamp_to_bounds, value, with, with_bool};
use super::super::super::portal::{X, Z, axis_name, portal_axis};
use super::super::super::portal_forcer::{Forcer, poi, positive};
use super::super::super::portal_kind::{END, PortalKind};
use super::{WITHOUT_UPDATE, state};
use crate::modded::betterend::portals;

pub(super) const ACTIVE: &str = "active";
pub const END_PORTAL: &str = "betterend:end_portal_block";
pub(super) const ETERNAL_FRAME: &str = "betterend:flavolite_runed_eternal";
const BASE: &str = "betterend:flavolite_tiles";
const PORTAL: &str = "portal";
const TICKET_RADIUS: u8 = 3;
/// How far `WunderPoiType.findPoiAround` looks unless told otherwise.
const COMMAND_RADIUS: i32 = 128;
/// `FRAME_POSITIONS`, `PORTAL_POSITIONS` and `BASE_POSITIONS`, in the order Java's sets have.
pub(super) const FRAME_PLACES: [[i32; 2]; 9] = [[0, 0], [1, 0], [2, 1], [3, 3], [0, 6], [1, 6], [3, 2], [3, 4], [2, 5]];
pub(super) const PORTAL_PLACES: [[i32; 2]; 13] =
    [[0, 0], [0, 2], [1, 1], [1, 4], [2, 2], [1, 3], [0, 1], [0, 4], [1, 0], [1, 2], [2, 1], [0, 3], [2, 3]];
const BASE_PLACES: [[i32; 2]; 7] = [[2, 0], [2, 1], [1, 1], [1, 2], [0, 1], [0, 2], [3, 0]];

/// `axis` is that of the ritual, which the portal stands across.
fn portal_direction(axis: usize) -> Direction {
    if axis == X { Direction::North } else { Direction::East }
}

/// The places on both sides of the middle, from `center` up.
pub(super) fn across(center: Pos, axis: usize, places: &'static [[i32; 2]]) -> impl Iterator<Item = Pos> {
    let [dx, _, dz] = portal_direction(axis).offset();
    places.iter().flat_map(move |[aside, up]| [*aside, -aside].map(|aside| [center[0] + dx * aside, center[1] + up, center[2] + dz * aside]))
}

/// A portal block standing along `axis`.
pub(super) fn portal_state(axis: usize, portal: usize) -> BlockState {
    with(with(state(END_PORTAL), "axis", axis_name(axis)), PORTAL, &portal.to_string())
}

pub fn is_eternal_portal(state: BlockState) -> bool {
    state.block().name() == END_PORTAL
}

/// `EndPortalBlock.PORTAL` of a portal block.
pub fn portal_id(state: BlockState) -> usize {
    value(state, PORTAL).and_then(|id| id.parse().ok()).unwrap_or(0)
}

impl World {
    /// `PortalBuilder.getStartingPos`.
    pub(in crate::world) fn eternal_start(&self, from: usize, to: usize, [x, y, z]: [f64; 3]) -> Pos {
        let scale = self.levels[from].dimension_type.teleportation_scale(self.levels[to].dimension_type);
        clamp_to_bounds(&self.levels[to].border, [x * scale, y, z * scale]).map(|value| value.floor() as i32)
    }

    /// `EndPortalBlock.getDestinationLevels`.
    pub(in crate::world) fn eternal_destinations(&self, from: usize, portal: usize) -> Vec<usize> {
        if self.levels[from].name != END {
            return self.level_index(END).into_iter().collect();
        }
        let first = portals::level(self, portal);
        let others = (0..self.levels.len()).filter(|&level| level != first && self.levels[level].name != END);
        std::iter::once(first).chain(others).collect()
    }

    /// `PortalBuilder.findPortalAround`, which keeps the area around what it finds loaded.
    pub(in crate::world) fn find_eternal_portal(&mut self, level: usize, around: Pos) -> Option<Pos> {
        let forcer = Forcer::new(PortalKind::Eternal, false)?;
        self.load_portal_search(level, around, forcer.search_radius);
        let found = self.find_closest_portal_position(level, around, &forcer)?;
        self.levels[level].chunk_map.add_ticket_with_radius((found[0] >> 4, found[2] >> 4), KINDS.portal, TICKET_RADIUS);
        Some(found)
    }

    /// `/be locate_portal` and `/be locate_portal_frame`: looks for the point of interest around, and marks in concrete
    /// where it looked from and what it found.
    pub fn mark_closest_portal(&mut self, level: usize, from: Pos, kind: &str) -> Option<Pos> {
        self.load_portal_search(level, from, COMMAND_RADIUS);
        let found = self.closest_portal_block(level, from, COMMAND_RADIUS, poi(kind));
        self.load_full_now(level, &[(from[0] >> 4, from[2] >> 4)]);
        let level = &mut self.levels[level];
        let mut mark = |pos: Pos, color: &str| level.set_block(pos, state(color), WITHOUT_UPDATE);
        match found {
            Some(found) => {
                mark(found, "minecraft:yellow_concrete");
                mark(from, "minecraft:light_blue_concrete");
            }
            None => {
                mark(from, "minecraft:red_concrete");
            }
        }
        found
    }

    /// `PortalBuilder.createPortal`; `axis` is that of the ritual.
    pub(in crate::world) fn create_eternal_portal(&mut self, level: usize, start: Pos, axis: usize, portal: usize) -> Option<Pos> {
        let forcer = Forcer::new(PortalKind::Eternal, false)?;
        let center = self.portal_spot(level, start, positive(axis), &forcer).or_else(|| self.levels[level].floating_portal_spot(start, &forcer))?;
        self.build_eternal_portal(level, center, axis, portal);
        Some(center)
    }

    /// `PortalBuilder.generatePortal`; `axis` is that of the ritual.
    pub(super) fn build_eternal_portal(&mut self, level: usize, center: Pos, axis: usize, portal: usize) {
        let below = [center[0], center[1] - 1, center[2]];
        self.block_state_loading(level, center);
        let level = &mut self.levels[level];
        let frame = with_bool(state(ETERNAL_FRAME), ACTIVE, true);
        for pos in across(below, axis, &FRAME_PLACES) {
            level.set_block(pos, frame, UPDATE_ALL);
        }
        let filling = portal_state(if axis == X { Z } else { X }, portal);
        for pos in across(center, axis, &PORTAL_PLACES) {
            level.set_block(pos, filling, UPDATE_ALL);
        }
        let along = portal_direction(axis);
        let (along, aside) = (along.offset(), along.clockwise().offset());
        for [x, y] in BASE_PLACES {
            for [x, y] in [[x, y], [-x, y], [x, -y], [-x, -y]] {
                let pos = [below[0] + along[0] * x + aside[0] * y, below[1], below[2] + along[2] * x + aside[2] * y];
                level.set_block(pos, state(BASE), UPDATE_ALL);
            }
        }
    }

    /// The axis of the ritual whose portal has this block.
    pub(in crate::world) fn eternal_axis(state: BlockState) -> usize {
        if portal_axis(state).unwrap_or(X) == X { Z } else { X }
    }
}
