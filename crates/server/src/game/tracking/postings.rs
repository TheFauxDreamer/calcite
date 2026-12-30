use std::sync::Arc;

use super::connection::Connection;
use crate::config::Tracking;
use crate::game::play::WaypointSource;
use crate::messages::SharedPacket;

#[derive(Default)]
pub struct Postings {
    last: Option<(u128, Connection, Arc<SharedPacket>)>,
}

impl Postings {
    pub fn update(&mut self, connection: &Connection, source: &WaypointSource, tuning: &Tracking) -> Arc<SharedPacket> {
        if let Some((uuid, posted, packet)) = &self.last
            && *uuid == source.uuid
            && posted == connection
        {
            return Arc::clone(packet);
        }
        let packet = connection.update(source, tuning);
        self.last = Some((source.uuid, connection.clone(), Arc::clone(&packet)));
        packet
    }
}
