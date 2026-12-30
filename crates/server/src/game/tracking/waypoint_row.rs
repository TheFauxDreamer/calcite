use super::connection::Connection;
use super::lookout::Lookout;
use super::postings::Postings;
use super::waypoints::Transmitter;
use crate::game::play::{WaypointReceiver, WaypointSource};
use crate::messages::ConnectionId;

struct Link {
    waypoint: Transmitter,
    seat: usize,
    connection: Connection,
}

#[derive(Default)]
pub struct Row {
    links: Vec<Link>,
    changes: u64,
    whole_at: Option<(u64, u64)>,
}

impl Row {
    pub fn len(&self) -> usize {
        self.links.len()
    }

    pub fn find(&self, waypoint: &Transmitter) -> Result<usize, usize> {
        self.links.binary_search_by(|link| link.waypoint.cmp(waypoint))
    }

    pub fn find_near(&self, rank: usize, waypoint: &Transmitter) -> Result<usize, usize> {
        let near = [rank, rank.wrapping_sub(1)].into_iter().find(|&at| self.links.get(at).is_some_and(|link| link.waypoint == *waypoint));
        near.map_or_else(|| self.find(waypoint), Ok)
    }

    pub fn connection(&self, at: usize) -> &Connection {
        &self.links[at].connection
    }

    pub fn is_within(&self, waypoints: &[Transmitter]) -> bool {
        self.links.iter().all(|link| waypoints.binary_search(&link.waypoint).is_ok())
    }

    pub fn first_entity(&self) -> usize {
        self.links.partition_point(|link| matches!(link.waypoint, Transmitter::Player(_)))
    }

    pub fn source(&mut self, lookout: &Lookout, at: usize) -> Option<WaypointSource> {
        let link = &mut self.links[at];
        lookout.source(link.waypoint, &mut link.seat)
    }

    pub fn joins(&mut self, waypoints: &[Transmitter], waypoint_changes: u64, own: ConnectionId) -> bool {
        let now = Some((waypoint_changes, self.changes));
        if self.whole_at == now {
            return true;
        }
        let whole = waypoints.iter().all(|waypoint| *waypoint == Transmitter::Player(own) || self.find(waypoint).is_ok());
        if whole {
            self.whole_at = now;
        }
        whole
    }

    pub fn clear(&mut self) -> Vec<Transmitter> {
        self.changes += 1;
        self.links.drain(..).map(|link| link.waypoint).collect()
    }

    pub fn insert(&mut self, waypoint: Transmitter, connection: Connection) {
        self.changes += 1;
        match self.find(&waypoint) {
            Ok(at) => self.links[at].connection = connection,
            Err(at) => self.links.insert(at, Link { waypoint, seat: 0, connection }),
        }
    }

    pub fn remove(&mut self, waypoint: &Transmitter) -> Option<Connection> {
        self.find(waypoint).ok().map(|at| self.remove_at(at))
    }

    fn remove_at(&mut self, at: usize) -> Connection {
        self.changes += 1;
        self.links.remove(at).connection
    }

    pub fn refresh(&mut self, lookout: &Lookout, (player, at): (ConnectionId, usize), (source, receiver): (&WaypointSource, &WaypointReceiver), postings: &mut Postings) -> bool {
        let link = &mut self.links[at];
        match link.connection.refresh(source, receiver, lookout.tuning) {
            Ok(false) => return true,
            Ok(true) => {
                lookout.send(player, postings.update(&link.connection, source, lookout.tuning));
                return true;
            }
            Err(()) => {}
        }
        let waypoint = link.waypoint;
        match Connection::make(source, receiver, lookout.tuning, &|| lookout.emblem(waypoint)) {
            Some(fresh) => {
                lookout.send(player, fresh.connect(source, lookout.tuning));
                link.connection = fresh;
                true
            }
            None => {
                self.remove_at(at);
                lookout.send(player, Connection::disconnect(source, lookout.tuning));
                false
            }
        }
    }
}
