use calcite_protocol::play;

use super::super::join::pack_block_position;
use super::{Movement, Situation};
use crate::game::blocks::held_entity_packet;
use crate::game::send;

const Y: usize = 1;
const SUPPORT_RESEND_TICKS: i32 = 200;
const SUPPORT_PROBE: f32 = 1.0e-5;

impl Movement {
    pub(super) fn force_send_support_blocks(&mut self, situation: &Situation) {
        if self.tick_count < self.last_support_send + SUPPORT_RESEND_TICKS {
            return;
        }
        self.last_support_send = self.tick_count;
        let place = &situation.place;
        let area = self.body.area(place.size);
        let below = (area.min[Y] - f64::from(SUPPORT_PROBE)).floor() as i32;
        let mut sent: Vec<[i32; 3]> = Vec::new();
        for [x, z] in [
            [area.min[0], area.min[2]],
            [area.max[0], area.min[2]],
            [area.min[0], area.max[2]],
            [area.max[0], area.max[2]],
        ] {
            let block = [x.floor() as i32, below, z.floor() as i32];
            if sent.contains(&block) {
                continue;
            }
            sent.push(block);
            let state = place.world.block_state(place.level, block);
            send(
                situation.commands,
                play::block_update(
                    pack_block_position(block[0], block[1], block[2]),
                    i32::from(state.id()),
                ),
            );
            if let Some(packet) = held_entity_packet(&place.world.levels[place.level], block) {
                send(situation.commands, packet);
            }
        }
    }
}
