use std::sync::Arc;

use calcite_java::mth::atan2;
use calcite_protocol::play::{self, WaypointIcon, WaypointShape};

use crate::config::Tracking;
use crate::game::play::{Emblem, WaypointReceiver, WaypointSource, chunk_of};
use crate::messages::SharedPacket;

const TRACK: i32 = 0;
const UNTRACK: i32 = 1;
const UPDATE: i32 = 2;
const BLACK: usize = 0;
const CLEARLY_WITHIN: f64 = 0.999;
const DRIFT_WITHIN_BLOCKS: f64 = 4.0;
const DISTANCE_ROUNDING: f64 = 1.0e-6;

#[derive(Clone, PartialEq)]
pub struct Icon {
    style: Option<String>,
    color: Option<i32>,
}

#[derive(Clone, PartialEq)]
pub enum Connection {
    Block { icon: Icon, last: [i32; 3] },
    Chunk { icon: Icon, last: (i32, i32) },
    Azimuth { icon: Icon, last_angle: f32 },
}

impl Connection {
    pub fn make(source: &WaypointSource, receiver: &WaypointReceiver, tuning: &Tracking, emblem: &dyn Fn() -> Option<Emblem>) -> Option<Connection> {
        if source.first_tick || ignores(source, receiver) {
            return None;
        }
        let emblem = emblem()?;
        let team_color = emblem.team_color.map(|color| match color {
            BLACK => tuning.black_team_color,
            other => tuning.team_colors[other],
        });
        let icon = Icon {
            style: emblem.icon.style,
            color: emblem.icon.color.or(team_color),
        };
        Some(if really_far(source, receiver, tuning) {
            Connection::Azimuth {
                icon,
                last_angle: angle(source, receiver),
            }
        } else if !chunk_visible(chunk_of(source.position), receiver) {
            Connection::Chunk {
                icon,
                last: chunk_of(source.position),
            }
        } else {
            Connection::Block {
                icon,
                last: block_of(source.position),
            }
        })
    }

    pub fn connect(&self, source: &WaypointSource, tuning: &Tracking) -> Arc<SharedPacket> {
        self.packet(TRACK, source, tuning)
    }

    pub fn update(&self, source: &WaypointSource, tuning: &Tracking) -> Arc<SharedPacket> {
        self.packet(UPDATE, source, tuning)
    }

    fn packet(&self, operation: i32, source: &WaypointSource, tuning: &Tracking) -> Arc<SharedPacket> {
        let (icon, shape) = match self {
            Connection::Block { icon, last } => (icon, WaypointShape::Block(*last)),
            Connection::Chunk { icon, last: (x, z) } => (icon, WaypointShape::Chunk(*x, *z)),
            Connection::Azimuth { icon, last_angle } => (icon, WaypointShape::Azimuth(*last_angle)),
        };
        packet(operation, source.uuid, Some(icon), &shape, tuning)
    }

    pub fn disconnect(source: &WaypointSource, tuning: &Tracking) -> Arc<SharedPacket> {
        packet(UNTRACK, source.uuid, None, &WaypointShape::Empty, tuning)
    }

    pub fn settles(link: Option<&Connection>, source: &WaypointSource, receiver: &WaypointReceiver) -> bool {
        match link {
            Some(Connection::Azimuth { .. }) => false,
            Some(Connection::Block { .. } | Connection::Chunk { .. }) => steadily_ignores(source, receiver) == Some(false),
            None => source.first_tick || steadily_ignores(source, receiver) == Some(true),
        }
    }

    pub fn refresh(&mut self, source: &WaypointSource, receiver: &WaypointReceiver, tuning: &Tracking) -> Result<bool, ()> {
        match self {
            Connection::Block { last, .. } => {
                let current = block_of(source.position);
                let dist = manhattan(*last, current);
                if dist > tuning.connection_reach || ignores(source, receiver) {
                    return Err(());
                }
                if dist <= 0 {
                    return Ok(false);
                }
                *last = current;
                Ok(true)
            }
            Connection::Chunk { last, .. } => {
                let current = chunk_of(source.position);
                let dist = chessboard(*last, current);
                if dist > tuning.connection_reach || ignores(source, receiver) || chunk_visible(*last, receiver) {
                    return Err(());
                }
                if dist <= 0 {
                    return Ok(false);
                }
                *last = current;
                Ok(true)
            }
            Connection::Azimuth { last_angle, .. } => {
                if ignores(source, receiver) || chunk_visible(chunk_of(source.position), receiver) || !really_far(source, receiver, tuning) {
                    return Err(());
                }
                let current = angle(source, receiver);
                if (current - *last_angle).abs() <= tuning.azimuth_tolerance {
                    return Ok(false);
                }
                *last_angle = current;
                Ok(true)
            }
        }
    }
}

fn packet(operation: i32, uuid: u128, icon: Option<&Icon>, shape: &WaypointShape, tuning: &Tracking) -> Arc<SharedPacket> {
    let icon = WaypointIcon {
        style: icon.and_then(|icon| icon.style.as_deref()).unwrap_or(&tuning.waypoint_style),
        color: icon.and_then(|icon| icon.color),
    };
    SharedPacket::new(play::waypoint(operation, uuid, &icon, shape).expect("the waypoint style was checked at startup"))
}

fn ignores(source: &WaypointSource, receiver: &WaypointReceiver) -> bool {
    if receiver.spectator {
        return false;
    }
    if source.spectator || source.carried.contains(&receiver.uuid) {
        return true;
    }
    let range = source.transmit_range.min(receiver.receive_range);
    !clearly_within(source, receiver, range) && f64::from(distance(source, receiver)) >= range
}

fn steadily_ignores(source: &WaypointSource, receiver: &WaypointReceiver) -> Option<bool> {
    if receiver.spectator {
        return Some(false);
    }
    if source.spectator {
        return Some(true);
    }
    let range = source.transmit_range.min(receiver.receive_range);
    if range <= 0.0 {
        return Some(true);
    }
    let (distance, slack) = (f64::from(distance(source, receiver)), DRIFT_WITHIN_BLOCKS + range * DISTANCE_ROUNDING);
    if !source.carried.is_empty() || (distance - range).abs() <= slack {
        return None;
    }
    Some(distance > range)
}

fn really_far(source: &WaypointSource, receiver: &WaypointReceiver, tuning: &Tracking) -> bool {
    !clearly_within(source, receiver, f64::from(tuning.really_far)) && distance(source, receiver) > tuning.really_far
}

fn chunk_visible(chunk: (i32, i32), receiver: &WaypointReceiver) -> bool {
    receiver.view.is_some_and(|view| view.in_view_distance(chunk))
}

fn distance(source: &WaypointSource, receiver: &WaypointReceiver) -> f32 {
    squared_distance(source, receiver).sqrt() as f32
}

fn squared_distance(source: &WaypointSource, receiver: &WaypointReceiver) -> f64 {
    let [x, y, z] = [0, 1, 2].map(|axis| (source.position[axis] - receiver.position[axis]) as f32);
    f64::from(x * x + y * y + z * z)
}

fn clearly_within(source: &WaypointSource, receiver: &WaypointReceiver, range: f64) -> bool {
    range > 0.0 && squared_distance(source, receiver) < range * range * CLEARLY_WITHIN
}

fn angle(source: &WaypointSource, receiver: &WaypointReceiver) -> f32 {
    let dx = receiver.position[0] - source.position[0];
    let dz = receiver.position[2] - source.position[2];
    atan2(dx, -dz) as f32
}

fn block_of(position: [f64; 3]) -> [i32; 3] {
    position.map(calcite_java::mth::floor)
}

fn manhattan(a: [i32; 3], b: [i32; 3]) -> i32 {
    let [x, y, z] = [0, 1, 2].map(|axis| b[axis].wrapping_sub(a[axis]).wrapping_abs() as f32);
    (x + y + z) as i32
}

fn chessboard(a: (i32, i32), b: (i32, i32)) -> i32 {
    let x = b.0.wrapping_sub(a.0).wrapping_abs();
    let z = b.1.wrapping_sub(a.1).wrapping_abs();
    x.max(z)
}
