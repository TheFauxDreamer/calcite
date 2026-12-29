use calcite_math::JavaFloat;
use calcite_physics::{Aabb, CollisionContext};

use super::World;
use super::blocks::Pos;
use super::interaction::clamp_to_bounds;
use super::modded::betterend::{is_eternal_portal, portal_id};
use super::portal::{X, Z, portal_axis};
use super::portal_forcer::Forcer;
use super::portal_kind::{NETHER, OVERWORLD, PortalKind};
use crate::modded::aether::config::config;
use super::rectangle::{FoundRectangle, largest_rectangle_around};
use crate::physics::{Dimensions, free_position};

const Y: usize = 1;
const MAX_PORTAL_SIZE: i32 = 21;
const QUARTER_TURN: f32 = 90.0;
const LARGE_ENTITY: f32 = 4.0;
const CENTER_MARGIN: f64 = 1.0e-6;

pub struct Traveler {
    pub position: [f64; 3],
    pub entry: Pos,
    pub size: Dimensions,
    pub spectator: bool,
    pub centers_forward: bool,
}

pub struct Exit {
    pub level: usize,
    pub position: [f64; 3],
    pub y_turn: f32,
    pub ticket: Option<Pos>,
}

impl World {
    /// Where a framed portal leads: `NetherPortalBlock.getPortalDestination`, and `AetherPortalBlock`'s, which is the
    /// same but for its dimensions and the portals it looks for and builds.
    pub fn framed_exit(&mut self, kind: PortalKind, from: usize, traveler: &Traveler) -> Option<Exit> {
        if kind == PortalKind::Eternal {
            return self.eternal_exit(from, traveler);
        }
        let destination = if kind == PortalKind::Aether {
            let config = config();
            if self.levels[from].name == config.portal_destination_dimension { &config.portal_return_dimension } else { &config.portal_destination_dimension }
        } else if self.levels[from].name == NETHER {
            OVERWORLD
        } else {
            NETHER
        };
        let to = self.level_index(destination)?;
        let forcer = Forcer::new(kind, destination == NETHER)?;
        let scale = self.levels[from].dimension_type.teleportation_scale(self.levels[to].dimension_type);
        let [x, y, z] = traveler.position;
        let approximate = clamp_to_bounds(&self.levels[to].border, [x * scale, y, z * scale]).map(|value| value.floor() as i32);
        self.load_portal_search(to, approximate, forcer.search_radius);
        let (exit, ticket) = match self.find_closest_portal_position(to, approximate, &forcer) {
            Some(found) => {
                (self.portal_rectangle(to, found), Some(found))
            }
            None if traveler.spectator && kind == PortalKind::Nether => return None,
            None => {
                let source_axis = portal_axis(self.levels[from].block(traveler.entry)).unwrap_or(X);
                let created = self.create_portal(to, approximate, source_axis, &forcer)?;
                self.levels[to].update_light();
                (created, None)
            }
        };
        Some(self.leave_through(from, traveler, to, &exit, ticket))
    }

    fn portal_rectangle(&mut self, level: usize, at: Pos) -> FoundRectangle {
        let state = self.levels[level].block(at);
        let axis = portal_axis(state).unwrap_or(X);
        self.reading_loaded(level, |world| {
            let level = &world.levels[level];
            largest_rectangle_around(at, (axis, MAX_PORTAL_SIZE), (Y, MAX_PORTAL_SIZE), |pos| level.block(pos) == state)
        })
    }

    fn leave_through(&mut self, from: usize, traveler: &Traveler, to: usize, exit: &FoundRectangle, ticket: Option<Pos>) -> Exit {
        let (axis, offset) = self.relative_portal_position(from, traveler);
        let (position, y_turn) = self.exit_position(to, exit, axis, offset, traveler.size);
        Exit { level: to, position, y_turn, ticket }
    }

    /// `EndPortalBlock.getPortalDestination`, Better End's: the first level that has a portal near by, or a new portal in
    /// the first of them.
    fn eternal_exit(&mut self, from: usize, traveler: &Traveler) -> Option<Exit> {
        let entrance = self.levels[from].block(traveler.entry);
        let portal = portal_id(entrance);
        let destinations = self.eternal_destinations(from, portal);
        for &to in &destinations {
            let start = self.eternal_start(from, to, traveler.position);
            if let Some(found) = self.find_eternal_portal(to, start) {
                let exit = self.portal_rectangle(to, found);
                return Some(self.leave_through(from, traveler, to, &exit, Some(found)));
            }
        }
        let to = *destinations.first()?;
        let start = self.eternal_start(from, to, traveler.position);
        let Some(built) = self.create_eternal_portal(to, start, World::eternal_axis(entrance), portal) else {
            crate::log::error(&format!("[betterend] Unable to find or build a portal exit in {}.", self.levels[to].name));
            return None;
        };
        self.levels[to].update_light();
        let exit = self.portal_rectangle(to, built);
        Some(self.leave_through(from, traveler, to, &exit, Some(built)))
    }

    fn relative_portal_position(&mut self, from: usize, traveler: &Traveler) -> (usize, [f64; 3]) {
        let state = self.levels[from].block(traveler.entry);
        let Some(axis) = portal_axis(state) else {
            return (X, [0.5, 0.0, 0.0]);
        };
        let area = self.reading_loaded(from, |world| {
            let level = &world.levels[from];
            largest_rectangle_around(traveler.entry, (axis, MAX_PORTAL_SIZE), (Y, MAX_PORTAL_SIZE), |pos| level.block(pos) == state)
        });
        let [right, up, forward] = relative_position(&area, axis, traveler.position, traveler.size);
        (axis, [right, up, if traveler.centers_forward { 0.0 } else { forward }])
    }

    fn exit_position(&self, to: usize, exit: &FoundRectangle, portal_axis_from: usize, offset: [f64; 3], size: Dimensions) -> ([f64; 3], f32) {
        let corner = exit.min_corner;
        let arrival = self.levels[to].block(corner);
        let eternal = is_eternal_portal(arrival);
        let axis = portal_axis(arrival).unwrap_or(X);
        let y_turn = if portal_axis_from == axis { 0.0 } else { QUARTER_TURN };
        // Better End does the first subtraction with floats, vanilla with doubles.
        let room = |length: i32, taken: f32| if eternal { f64::from(length as f32 - taken) } else { f64::from(length) - f64::from(taken) };
        let right = f64::from(size.width) / 2.0 + room(exit.axis1_size, size.width) * offset[0];
        let up = room(exit.axis2_size, size.height) * offset[1];
        let forward = 0.5 + offset[2];
        let x_aligned = axis == X;
        let [x, y, z] = corner.map(f64::from);
        let target = [x + if x_aligned { right } else { forward }, y + up, z + if x_aligned { forward } else { right }];
        (self.collision_free_position(to, target, size), y_turn)
    }

    fn collision_free_position(&self, level: usize, bottom_center: [f64; 3], size: Dimensions) -> [f64; 3] {
        if size.width > LARGE_ENTITY || size.height > LARGE_ENTITY {
            return bottom_center;
        }
        let half_height = f64::from(size.height) / 2.0;
        let width = f64::from(size.width);
        let center = [bottom_center[0], bottom_center[1] + half_height, bottom_center[2]];
        let half = width / 2.0;
        let allowed = Aabb::new([center[0] - half, center[1], center[2] - half], [center[0] + half, center[1], center[2] + half])
            .expand_towards([0.0, 1.0, 0.0])
            .inflate([CENTER_MARGIN; 3]);
        let found = free_position(&self.levels[level], &CollisionContext::empty(), &allowed, center, [width, f64::from(size.height), width]);
        found.map_or(bottom_center, |[x, y, z]| [x, y - half_height, z])
    }
}


fn relative_position(area: &FoundRectangle, axis: usize, position: [f64; 3], size: Dimensions) -> [f64; 3] {
    let width = f64::from(area.axis1_size) - f64::from(size.width);
    let height = f64::from(area.axis2_size) - f64::from(size.height);
    let corner = area.min_corner.map(f64::from);
    let inverse_lerp = |value: f64, end: f64| (value / end).java_clamp(0.0, 1.0);
    let right = if width > 0.0 { inverse_lerp(position[axis] - (corner[axis] + f64::from(size.width) / 2.0), width) } else { 0.5 };
    let up = if height > 0.0 { inverse_lerp(position[Y] - corner[Y], height) } else { 0.0 };
    let forward_axis = if axis == X { Z } else { X };
    [right, up, position[forward_axis] - (corner[forward_axis] + 0.5)]
}
