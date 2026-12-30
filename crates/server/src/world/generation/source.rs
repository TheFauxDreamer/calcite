use calcite_world::Section;
use calcite_worldgen::ProtoChunk;

use crate::world::chunk_map::{ChunkPos, ChunkStatus};
use crate::world::light::{LightBlocks, LightChange, light_edits, sky_light_sources};
use crate::world::proto::{Draft, Proto};
use crate::world::workers::Returned;

pub(super) enum Source {
    Draft(Box<Draft>),
    Proto(Box<Proto>),
}

impl Source {
    pub(super) fn into_draft(self) -> Draft {
        match self {
            Source::Draft(draft) => *draft,
            Source::Proto(proto) => Draft::new(*proto),
        }
    }

    pub(super) fn into_proto(self) -> Proto {
        match self {
            Source::Draft(draft) => draft.into_proto(),
            Source::Proto(proto) => *proto,
        }
    }
}

fn returned(draft: Draft, rests: bool) -> Returned {
    if draft.proto.status < ChunkStatus::InitializeLight {
        if rests && !draft.proto.is_upgrading() {
            return Returned::Rested(Box::new(draft.into_proto()));
        }
        return Returned::Draft(Box::new(draft));
    }
    let before: Vec<(usize, Section)> = (0..draft.raw.section_count())
        .filter(|&index| draft.raw.section(index).written())
        .map(|index| (index, draft.proto.chunk.sections[index].clone()))
        .collect();
    let proto = draft.into_proto();
    let changed = (!before.is_empty()).then(|| LightChange {
        edits: light_edits(&before, &proto.chunk),
        sources: Box::new(sky_light_sources(&proto.chunk)),
        blocks: LightBlocks::from_chunk(&proto.chunk),
    });
    Returned::Settled(Box::new(proto), changed)
}

pub(super) fn kept_chunks(meta: Vec<(ChunkPos, Proto, bool)>, raws: Vec<ProtoChunk>, resting: &[ChunkPos]) -> Vec<(ChunkPos, Returned)> {
    meta.into_iter()
        .zip(raws)
        .filter(|((_, _, kept), _)| *kept)
        .map(|((other, proto, _), raw)| (other, returned(Draft { proto, raw }, resting.contains(&other))))
        .collect()
}
