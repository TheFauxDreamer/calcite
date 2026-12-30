use std::sync::Arc;

use calcite_data::packets::play::clientbound;
use calcite_protocol::{PacketWriter, varint_size, write_varint};
use calcite_nbt::{Compound, Tag};
use calcite_world::{Chunk, Container, HeightmapKind, Palette};

use super::Level;
use super::block_entities::BlockEntities;
use super::blocks::Pos;
use super::light::LightData;

const CLIENT_HEIGHTMAPS: [(i32, HeightmapKind); 3] = [
    (1, HeightmapKind::WorldSurface),
    (5, HeightmapKind::MotionBlockingNoLeaves),
    (4, HeightmapKind::MotionBlocking),
];
const EMPTY_NBT: u8 = 0;
const SECTION_COUNTS: usize = 4;
const SMALL_FIELDS: usize = 32;

struct EntityEntry {
    pos: Pos,
    kind: u16,
    tag: Compound,
}

pub struct ChunkSnapshot {
    pos: (i32, i32),
    chunk: Arc<Chunk>,
    light: LightData,
    entities: Vec<EntityEntry>,
}

impl ChunkSnapshot {
    pub fn of(level: &Level, pos: (i32, i32), chunk: &Arc<Chunk>, entities: &BlockEntities) -> ChunkSnapshot {
        ChunkSnapshot {
            pos,
            chunk: Arc::clone(chunk),
            light: LightData::of(level.light.column(pos), level.light.min_light_section(), level.light.light_section_count(), None),
            entities: entities.iter().map(|entity| EntityEntry { pos: entity.pos, kind: entity.kind, tag: entity.update_tag() }).collect(),
        }
    }
}

pub fn encode(ChunkSnapshot { pos: (x, z), chunk, light, entities }: ChunkSnapshot) -> Vec<u8> {
    let heights: usize = CLIENT_HEIGHTMAPS.iter().map(|&(_, kind)| chunk.heightmap(kind).len() * size_of::<u64>()).sum();
    let sections: usize = chunk.sections.iter().map(|section| SECTION_COUNTS + container_size(&section.blocks) + container_size(&section.biomes)).sum();
    let mut packet = PacketWriter::with_capacity(clientbound::LEVEL_CHUNK_WITH_LIGHT, SMALL_FIELDS + heights + sections + light.size());
    packet.i32(x).i32(z).varint(CLIENT_HEIGHTMAPS.len() as i32);
    for (id, kind) in CLIENT_HEIGHTMAPS {
        let longs = chunk.heightmap(kind);
        packet.varint(id).varint(longs.len() as i32).longs(longs);
    }
    packet.varint(sections as i32);
    for section in chunk.sections.iter() {
        packet.i16(section.non_air as i16).i16(section.fluids as i16);
        write_container(packet.buffer(), &section.blocks);
        write_container(packet.buffer(), &section.biomes);
    }
    packet.varint(entities.len() as i32);
    for EntityEntry { pos: [x, y, z], kind, tag } in entities {
        packet
            .u8((((x & 15) << 4) | (z & 15)) as u8)
            .i16(y as i16)
            .varint(i32::from(kind));
        if tag.is_empty() {
            packet.u8(EMPTY_NBT);
        } else {
            packet.nbt(&Tag::Compound(tag));
        }
    }
    light.write(&mut packet);
    packet.finish()
}

fn container_size(container: &Container) -> usize {
    let palette = match container.palette() {
        Palette::Single(value) => varint_size(value as i32),
        Palette::Indirect(entries) => varint_size(entries.len() as i32) + entries.iter().map(|entry| varint_size(entry as i32)).sum::<usize>(),
        Palette::Global => 0,
    };
    1 + palette + container.word_count() * size_of::<u64>()
}

pub(super) fn write_container(out: &mut Vec<u8>, container: &Container) {
    out.push(container.bits());
    match container.palette() {
        Palette::Single(value) => write_varint(out, value as i32),
        Palette::Indirect(entries) => {
            write_varint(out, entries.len() as i32);
            for entry in entries.iter() {
                write_varint(out, entry as i32);
            }
        }
        Palette::Global => {}
    }
    let start = out.len();
    out.resize(start + container.word_count() * size_of::<u64>(), 0);
    container.write_words(&mut out[start..]);
}

#[cfg(test)]
mod tests {
    use calcite_world::{Container, ContainerKind};

    use super::{container_size, write_container};

    fn check(container: &Container) {
        let mut expected = Vec::new();
        container.with_words(|words| words.iter().for_each(|word| expected.extend_from_slice(&word.to_be_bytes())));
        let mut written = vec![7; 3];
        write_container(&mut written, container);
        assert_eq!(written.len(), 3 + container_size(container));
        assert!(written.ends_with(&expected));
        assert_eq!(container.word_count() * size_of::<u64>(), expected.len());
    }

    #[test]
    fn a_container_takes_the_size_it_announces() {
        check(&Container::single(300));
        let palette = [0u16, 1, 9, 130, 20_000, 77];
        for id in [|at: usize| (at >> 8) as u32 % 6, |at: usize| (at * at / 7) as u32 % 6] {
            check(&Container::indirect(ContainerKind::Blocks, &palette, 4, id));
        }
        let wide: Vec<u16> = (0..200).collect();
        check(&Container::indirect(ContainerKind::Blocks, &wide, 8, |at| (at * 31 / 5) as u32 % 200));
        check(&Container::global(ContainerKind::Blocks, 15, |at| (at * 13) as u32 % 20_000));
    }
}
