use calcite_protocol::PacketError;
use calcite_protocol::configuration::Serverbound;
use calcite_protocol::custom_payload::Payload;

use super::fabric::Out;
use super::login::unexpected_query;
use super::{Connection, Flow, Phase};
use crate::messages::Event;

impl Connection<'_> {
    pub(super) fn receive_configuration(&mut self, packet: &[u8]) -> Flow {
        let packet = match Serverbound::decode(packet) {
            Ok(packet) => packet,
            Err(error) => return self.fail(&error.java_message()),
        };
        if let Some(handshake) = &mut self.fabric
            && let Some(outs) = handshake.receive(&packet)
        {
            let state = self.state;
            for out in outs {
                match out {
                    Out::Send(reply) => self.send(&reply),
                    Out::Start => {
                        for packet in state.sync.opening() {
                            self.send(packet);
                        }
                    }
                    Out::Finish => {
                        self.fabric = None;
                        self.send(state.sync.known_packs());
                    }
                    Out::Refuse(reason) => return self.disconnect(&reason),
                    Out::Fail(cause) => return self.fail(&PacketError::Malformed { name: "minecraft:custom_payload", cause }.java_message()),
                }
            }
            return Flow::Continue;
        }
        match packet {
            Serverbound::CustomPayload(Payload::Kept { ref channel, .. }) if channel == crate::modded::recipe_sync::SUPPORTED => {
                self.notify(Event::Configuration { id: self.id, packet })
            }
            Serverbound::CookieResponse => self.disconnect(&unexpected_query()),
            Serverbound::CustomPayload(Payload::Discarded | Payload::Kept { .. })
            | Serverbound::Pong
            | Serverbound::CustomClickAction => Flow::Continue,
            packet => {
                if packet == Serverbound::FinishConfiguration {
                    self.phase = Phase::Play;
                }
                self.notify(Event::Configuration {
                    id: self.id,
                    packet,
                })
            }
        }
    }
}
