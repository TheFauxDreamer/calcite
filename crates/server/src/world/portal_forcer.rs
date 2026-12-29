use calcite_data::{Block, BlockState, Direction};
use std::sync::LazyLock;

use calcite_data::poi_types;
use calcite_world::{HeightmapKind, Occupancy};

use super::{Level, World};
use super::blocks::{Pos, UPDATE_ALL, named};
use super::interaction::{with, within_bounds};
use super::modded::betterend::END_PORTAL;
use super::portal_kind::PortalKind;
use super::tags::block_tag;
use super::portal::{AETHER_PORTAL, PORTAL, axis_name, portal_axis};
use super::rectangle::FoundRectangle;

const NETHER_RADIUS: i32 = 16;
const OVERWORLD_RADIUS: i32 = 128;
const SPIRAL_RADIUS: i32 = 16;
const PORTAL_FLAGS: u32 = 18;
const MIN_FALLBACK_Y: i32 = 70;
const FALLBACK_HEADROOM: i32 = 9;
const NETHER_PORTAL: &str = "minecraft:nether_portal";

const ETERNAL_PORTAL_POI: &str = "betterend:eternal_portal";
/// `PortalBuilder.GENERATE_SEARCH_RADIUS`, which it loads chunks within, and `PROBE_FOOTPRINT`.
const GENERATE_RADIUS: i32 = 16;
const PROBE_FOOTPRINT: i32 = 4;
const AETHER_PORTAL_POI: &str = "aether:aether_portal";
const AETHER_SPIRAL_RADIUS: i32 = 64;
const AETHER_PORTAL_BLACKLIST: &str = "aether:aether_portal_blacklist";

pub(super) fn poi(name: &str) -> Option<u16> {
    poi_types().iter().position(|kind| kind.name == name).map(|index| index as u16)
}

static NETHER_PORTAL_KIND: LazyLock<Option<u16>> = LazyLock::new(|| poi(NETHER_PORTAL));
static AETHER_PORTAL_KIND: LazyLock<Option<u16>> = LazyLock::new(|| poi(AETHER_PORTAL_POI));
static ETERNAL_PORTAL_KIND: LazyLock<Option<u16>> = LazyLock::new(|| poi(ETERNAL_PORTAL_POI));

/// How portals of a kind are looked for and built: vanilla's `PortalForcer`, or `AetherPortalForcer`, which searches
/// further, only builds in air, and won't stand on some blocks. Better End's `PortalBuilder` looks far around, but stops
/// at the closest spot and beyond a few chunks only looks at what is loaded; what it builds is in
/// `modded::betterend::portal`.
pub(super) struct Forcer {
    pub search_radius: i32,
    spiral_radius: i32,
    poi: Option<u16>,
    frame: BlockState,
    portal: Block,
    aether: bool,
    eternal: bool,
}

impl Forcer {
    pub fn new(kind: PortalKind, to_nether: bool) -> Option<Forcer> {
        Some(match kind {
            PortalKind::Aether => Forcer {
                search_radius: OVERWORLD_RADIUS,
                spiral_radius: AETHER_SPIRAL_RADIUS,
                poi: *AETHER_PORTAL_KIND,
                frame: named("minecraft:glowstone").default_state(),
                portal: AETHER_PORTAL.as_ref()?.portal,
                aether: true,
                eternal: false,
            },
            PortalKind::Eternal => Forcer {
                search_radius: OVERWORLD_RADIUS,
                spiral_radius: OVERWORLD_RADIUS,
                poi: *ETERNAL_PORTAL_KIND,
                frame: BlockState::AIR,
                portal: Block::from_name(END_PORTAL)?,
                aether: false,
                eternal: true,
            },
            _ => Forcer {
                search_radius: if to_nether { NETHER_RADIUS } else { OVERWORLD_RADIUS },
                spiral_radius: SPIRAL_RADIUS,
                poi: *NETHER_PORTAL_KIND,
                frame: named("minecraft:obsidian").default_state(),
                portal: *PORTAL,
                aether: false,
                eternal: false,
            },
        })
    }

    fn max_y(&self, level: &Level) -> i32 {
        if self.eternal { level.max_y().min(level.min_y() + level.dimension_type.logical_height) - 1 } else { level.max_placeable_portal_y() }
    }

    fn replaces(&self, state: BlockState) -> bool {
        if self.aether { state.is_air() } else { state.block().is_replaceable() && state.fluid_state().is_empty() }
    }

    fn stands_on(&self, state: BlockState) -> bool {
        if self.aether { !state.is_air() && !block_tag(AETHER_PORTAL_BLACKLIST).contains(state) } else { state.is_solid() }
    }
}

fn distance_sqr(first: Pos, second: Pos) -> f64 {
    (0..3).map(|axis| f64::from(first[axis] - second[axis]).powi(2)).sum()
}

fn offset(pos: Pos, [dx, dy, dz]: [i32; 3]) -> Pos {
    [pos[0] + dx, pos[1] + dy, pos[2] + dz]
}

pub(super) fn positive(axis: usize) -> Direction {
    if axis == 0 { Direction::East } else { Direction::South }
}

impl World {
    pub(super) fn find_closest_portal_position(&mut self, level: usize, approximate: Pos, forcer: &Forcer) -> Option<Pos> {
        self.closest_portal_block(level, approximate, forcer.search_radius, forcer.poi)
    }

    /// The closest point of interest of a kind whose block has a horizontal axis.
    pub(super) fn closest_portal_block(&mut self, level: usize, approximate: Pos, radius: i32, kind: Option<u16>) -> Option<Pos> {
        let records = self.levels[level].poi.borrow_mut().in_square_records(&|found| Some(found) == kind, approximate, radius, Occupancy::Any);
        let mut best: Option<Pos> = None;
        for pos in records.into_iter().map(|record| record.pos) {
            if !self.levels[level].within_border(pos) || portal_axis(self.block_state_loading(level, pos)).is_none() {
                continue;
            }
            let key = |candidate: Pos| (distance_sqr(candidate, approximate), candidate[1]);
            if best.is_none_or(|found| key(pos) < key(found)) {
                best = Some(pos);
            }
        }
        best
    }

    pub(super) fn create_portal(&mut self, level: usize, origin: Pos, portal_axis: usize, forcer: &Forcer) -> Option<FoundRectangle> {
        let direction = positive(portal_axis);
        let spot = self.portal_spot(level, origin, direction, forcer);
        let target = &mut self.levels[level];
        let max_placeable = target.max_placeable_portal_y();
        let corner = match spot {
            Some(found) => found,
            None => target.build_fallback_platform(origin, direction, max_placeable, forcer)?,
        };
        target.place_portal_frame(corner, direction, portal_axis, forcer);
        Some(FoundRectangle { min_corner: corner, axis1_size: 2, axis2_size: 3 })
    }

    pub(super) fn portal_spot(&mut self, level: usize, origin: Pos, direction: Direction, forcer: &Forcer) -> Option<Pos> {
        let max_placeable = forcer.max_y(&self.levels[level]);
        let min_y = self.levels[level].min_y();
        let mut full: Option<(f64, Pos)> = None;
        let mut partial: Option<(f64, Pos)> = None;
        let step = direction.offset();
        for column in spiral_around(origin, forcer.spiral_radius) {
            if forcer.eternal {
                let ring = (column[0] - origin[0]).abs().max((column[2] - origin[2]).abs());
                if full.is_some_and(|(closest, _)| f64::from(ring) * f64::from(ring) >= closest) {
                    break;
                }
                if ring > GENERATE_RADIUS && !self.probe_loaded(level, origin, column) {
                    continue;
                }
            }
            let height = max_placeable.min(self.height_loading(level, HeightmapKind::MotionBlocking, column[0], column[2]));
            let ahead = offset(column, step);
            if !self.levels[level].within_border(column) || !self.levels[level].within_border(ahead) {
                continue;
            }
            let mut y = height;
            while y >= min_y {
                let mut pos = [column[0], y, column[2]];
                if self.can_portal_replace(level, pos, forcer) {
                    let first_empty = y;
                    while y > min_y && self.can_portal_replace(level, Direction::Down.relative(pos), forcer) {
                        y -= 1;
                        pos = [column[0], y, column[2]];
                    }
                    if y + 4 <= max_placeable {
                        let rise = first_empty - y;
                        if rise <= 0 || rise >= 3 {
                            let base = [column[0], y, column[2]];
                            if self.can_host_frame(level, base, direction, 0, forcer) {
                                let distance = distance_sqr(origin, base);
                                if self.can_host_frame(level, base, direction, -1, forcer)
                                    && self.can_host_frame(level, base, direction, 1, forcer)
                                    && full.is_none_or(|(closest, _)| closest > distance)
                                {
                                    full = Some((distance, base));
                                }
                                if full.is_none() && partial.is_none_or(|(closest, _)| closest > distance) {
                                    partial = Some((distance, base));
                                }
                            }
                        }
                    }
                }
                y -= 1;
            }
        }
        full.or(partial).map(|(_, found)| found)
    }

    /// `PortalBuilder.isColumnLoaded`: whether the chunks around a column are loaded, or near enough to load.
    fn probe_loaded(&self, level: usize, origin: Pos, column: Pos) -> bool {
        let near = |axis: usize, chunk: i32| {
            let reach = GENERATE_RADIUS + PROBE_FOOTPRINT;
            ((origin[axis] - reach) >> 4..=(origin[axis] + reach) >> 4).contains(&chunk)
        };
        let chunk_map = &self.levels[level].chunk_map;
        [-PROBE_FOOTPRINT, PROBE_FOOTPRINT].iter().all(|dx| {
            [-PROBE_FOOTPRINT, PROBE_FOOTPRINT].iter().all(|dz| {
                let chunk = ((column[0] + dx) >> 4, (column[2] + dz) >> 4);
                near(0, chunk.0) && near(2, chunk.1) || chunk_map.is_full(chunk)
            })
        })
    }

    fn can_portal_replace(&mut self, level: usize, pos: Pos, forcer: &Forcer) -> bool {
        let state = self.block_state_loading(level, pos);
        forcer.replaces(state)
    }

    fn can_host_frame(&mut self, level: usize, origin: Pos, direction: Direction, across: i32, forcer: &Forcer) -> bool {
        let step = direction.offset();
        let side = direction.clockwise().offset();
        for width in -1..3 {
            for height in -1..4 {
                let at = offset(origin, [step[0] * width + side[0] * across, height, step[2] * width + side[2] * across]);
                if height < 0 && !forcer.stands_on(self.block_state_loading(level, at)) {
                    return false;
                }
                if height >= 0 && !self.can_portal_replace(level, at, forcer) {
                    return false;
                }
            }
        }
        true
    }
}

impl Level {
    fn max_placeable_portal_y(&self) -> i32 {
        self.max_y().min(self.min_y() + self.dimension_type.logical_height - 1)
    }

    fn place_portal_frame(&mut self, corner: Pos, direction: Direction, portal_axis: usize, forcer: &Forcer) {
        let step = direction.offset();
        for width in -1..3 {
            for height in -1..4 {
                if width == -1 || width == 2 || height == -1 || height == 3 {
                    self.set_block(offset(corner, [width * step[0], height, width * step[2]]), forcer.frame, UPDATE_ALL);
                }
            }
        }
        let portal = with(forcer.portal.default_state(), "axis", axis_name(portal_axis));
        for width in 0..2 {
            for height in 0..3 {
                self.set_block(offset(corner, [width * step[0], height, width * step[2]]), portal, PORTAL_FLAGS);
            }
        }
    }

    /// Where `PortalBuilder.createPortal` puts a portal that fits nowhere.
    pub(super) fn floating_portal_spot(&self, origin: Pos, forcer: &Forcer) -> Option<Pos> {
        let min_start = (self.min_y() + 1).max(MIN_FALLBACK_Y);
        let max_start = forcer.max_y(self) - FALLBACK_HEADROOM;
        let spot = |low: i32, high: i32| [origin[0], origin[1].clamp(low, high), origin[2]];
        (max_start >= min_start).then(|| spot(min_start, max_start)).filter(|&spot| self.within_border(spot))
    }

    fn build_fallback_platform(&mut self, origin: Pos, direction: Direction, max_placeable: i32, forcer: &Forcer) -> Option<Pos> {
        let min_start = (self.min_y() + 1).max(MIN_FALLBACK_Y);
        let max_start = max_placeable - FALLBACK_HEADROOM;
        if max_start < min_start {
            return None;
        }
        let step = direction.offset();
        let corner = if forcer.aether {
            let corner = [origin[0], origin[1].clamp(min_start, max_start), origin[2]];
            if !self.within_border(corner) {
                return None;
            }
            corner
        } else {
            let wanted = [f64::from(origin[0] - step[0]), f64::from(origin[1].clamp(min_start, max_start)), f64::from(origin[2] - step[2])];
            super::interaction::clamp_to_bounds(&self.border, wanted).map(|value| value.floor() as i32)
        };
        let side = direction.clockwise().offset();
        for across in -1..2 {
            for width in 0..2 {
                for height in -1..3 {
                    let state = if height < 0 { forcer.frame } else { BlockState::AIR };
                    let at = offset(corner, [width * step[0] + across * side[0], height, width * step[2] + across * side[2]]);
                    self.set_block(at, state, UPDATE_ALL);
                }
            }
        }
        Some(corner)
    }

    fn within_border(&self, pos: Pos) -> bool {
        within_bounds(&self.border, f64::from(pos[0]), f64::from(pos[2]))
    }
}

pub fn spiral_around(center: Pos, radius: i32) -> Vec<Pos> {
    let first = Direction::East.offset();
    let second = Direction::South.offset();
    let directions = [first, second, first.map(|value| -value), second.map(|value| -value)];
    let mut last = offset(center, second);
    let legs = 4 * radius;
    let (mut leg, mut leg_size, mut leg_index) = (-1, 0, 0);
    let mut columns = Vec::new();
    loop {
        last = offset(last, directions[((leg + 4) % 4) as usize]);
        if leg_index >= leg_size {
            if leg >= legs {
                return columns;
            }
            leg += 1;
            leg_index = 0;
            leg_size = leg / 2 + 1;
        }
        leg_index += 1;
        columns.push(last);
    }
}
