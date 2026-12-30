use std::sync::Arc;

use calcite_world::pos_hash::PosMap;

use crate::game::Peer;
use crate::messages::{Command, ConnectionId, SharedPacket};

#[derive(Default)]
pub struct Parcels {
    addresses: Vec<ConnectionId>,
    commands: Vec<Vec<Command>>,
}

impl Parcels {
    pub fn address(&mut self, addresses: impl Iterator<Item = ConnectionId>) {
        self.addresses.clear();
        self.addresses.extend(addresses);
        if self.commands.len() < self.addresses.len() {
            self.commands.resize_with(self.addresses.len(), Vec::new);
        }
    }

    pub fn add(&mut self, to: &[ConnectionId], packet: &Arc<SharedPacket>) {
        let mut to = to.iter().copied().peekable();
        for (&address, commands) in self.addresses.iter().zip(&mut self.commands) {
            while to.next_if(|&id| id < address).is_some() {}
            match to.peek() {
                Some(&id) if id == address => commands.push(Command::SendShared(Arc::clone(packet))),
                Some(_) => {}
                None => return,
            }
        }
    }

    pub(in crate::game) fn deliver(&mut self, peers: &PosMap<ConnectionId, Peer>) {
        for (id, commands) in self.addresses.iter().zip(&mut self.commands).filter(|(_, commands)| !commands.is_empty()) {
            match peers.get(id) {
                Some(peer) => peer.commands.send_all(commands),
                None => commands.clear(),
            }
        }
    }
}
