use std::sync::Arc;

use calcite_data::packets::play::clientbound;
use calcite_lighting::{ColumnLight, DataLayer, LAYER_BYTES, LightLayer};
use calcite_protocol::{PacketWriter, varint_size};

use super::changes::{Filters, SectionBits};
use crate::messages::SharedPacket;

const POSITION_BYTES: usize = 10;
const LAYERS: [LightLayer; 2] = [LightLayer::Sky, LightLayer::Block];

pub struct LightData {
    masks: [Vec<u8>; 4],
    layers: [Vec<DataLayer>; 2],
}

pub fn light_update(
    column: Option<&ColumnLight>,
    min_section: i32,
    count: usize,
    (x, z): (i32, i32),
    filters: &Filters,
) -> Arc<SharedPacket> {
    let light = LightData::of(column, min_section, count, Some(filters));
    SharedPacket::deferred(move || {
        let mut packet = PacketWriter::with_capacity(clientbound::LIGHT_UPDATE, POSITION_BYTES + light.size());
        packet.varint(x).varint(z);
        light.write(&mut packet);
        packet.finish()
    })
}

impl LightData {
    pub fn of(column: Option<&ColumnLight>, min_section: i32, count: usize, filters: Option<&Filters>) -> LightData {
        let mut masks: [SectionBits; 4] = Default::default();
        let mut layers: [Vec<DataLayer>; 2] = [Vec::new(), Vec::new()];
        if let Some(column) = column {
            for index in 0..count {
                for (slot, layer) in LAYERS.into_iter().enumerate() {
                    let wanted = filters.is_none_or(|filters| filter(filters, layer).contains(index));
                    let section_y = min_section + index as i32;
                    let Some(data) = column.data_layer(layer, section_y).filter(|_| wanted) else {
                        continue;
                    };
                    if data.is_empty() {
                        masks[2 + slot].insert(index);
                    } else {
                        masks[slot].insert(index);
                        layers[slot].push(data.clone());
                    }
                }
            }
        }
        LightData { masks: masks.map(|mask| mask.to_bytes()), layers }
    }

    pub fn size(&self) -> usize {
        let masks: usize = self.masks.iter().map(|bytes| varint_size(bytes.len() as i32) + bytes.len()).sum();
        let layers: usize = self.layers.iter().map(|list| varint_size(list.len() as i32) + list.len() * (varint_size(LAYER_BYTES as i32) + LAYER_BYTES)).sum();
        masks + layers
    }

    pub fn write(&self, packet: &mut PacketWriter) {
        for bytes in &self.masks {
            packet.varint(bytes.len() as i32).bytes(bytes);
        }
        for list in &self.layers {
            packet.varint(list.len() as i32);
            for layer in list {
                packet.varint(LAYER_BYTES as i32).bytes(&layer.to_bytes());
            }
        }
    }
}

fn filter(filters: &Filters, layer: LightLayer) -> &SectionBits {
    match layer {
        LightLayer::Sky => &filters.sky,
        LightLayer::Block => &filters.block,
    }
}
