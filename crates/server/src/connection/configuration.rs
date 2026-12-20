use calcite_protocol::configuration::Serverbound;
use calcite_protocol::custom_payload::Payload;

use super::fabric::Step;
use super::login::unexpected_query;
use super::{Connection, Flow, Phase};
use crate::messages::Event;

impl Connection<'_> {
    pub(super) fn receive_configuration(&mut self, packet: &[u8]) -> Flow {
        let packet = match Serverbound::decode(packet) {
            Ok(packet) => packet,
            Err(error) => return self.fail(&error.java_message()),
        };
        if let Some(handshake) = &mut self.fabric {
            match handshake.receive(&packet) {
                Step::Pass => {}
                Step::Handled => return Flow::Continue,
                Step::Send(reply) => {
                    self.send(reply);
                    return Flow::Continue;
                }
                Step::Release => {
                    self.fabric = None;
                    let state = self.state;
                    for packet in &state.sync.start {
                        self.send(packet);
                    }
                    return Flow::Continue;
                }
                Step::Refuse(reason) => return self.disconnect(&reason),
            }
        }
        match packet {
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
