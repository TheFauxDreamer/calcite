use calcite_data::BlockState;
use calcite_worldgen::template::TemplateLevel;
use calcite_worldgen::HeightmapKind;
use calcite_worldgen::feature::place_feature;

use crate::definition::{ElementDef, Projection, TemplateId};
use crate::geometry::{Mirror, Rotation};
use crate::piece::{Piece, PieceData};
use crate::place::Placing;
use calcite_worldgen::template::processor::{Processor, ignore_structure_blocks, ignore_structure_blocks_and_air, processor_list};
use calcite_worldgen::template::{PlaceSettings, place_in_world};

const UPDATE_KNOWN_SHAPE_CLIENTS: u32 = 18;
const LOWEST_IN_THE_END: i32 = 5;

static JIGSAW_REPLACEMENT: Processor = Processor::JigsawReplacement;
static TERRAIN_MATCHING: Processor = Processor::Gravity { heightmap: HeightmapKind::WorldSurfaceWg, offset: -1 };

pub fn post_process<L: TemplateLevel>(piece: &Piece, placing: &mut Placing<L>) {
    let PieceData::Jigsaw(jigsaw) = &piece.data else {
        return;
    };
    place_element(jigsaw.element, jigsaw.position, jigsaw.rotation, jigsaw.apply_waterlogging, placing);
}

fn place_element<L: TemplateLevel>(element: &ElementDef, position: [i32; 3], rotation: Rotation, waterlogging: bool, placing: &mut Placing<L>) -> bool {
    match *element {
        ElementDef::Empty => true,
        ElementDef::Single { end: true, .. } if !has_room(position, placing) => false,
        ElementDef::Single { template, legacy, projection, processors, override_waterlogging, .. } => {
            let single = Single { template, legacy, projection, processors };
            place_single(&single, position, rotation, override_waterlogging.unwrap_or(waterlogging), placing)
        }
        ElementDef::Feature { feature, .. } => place_feature(placing.level, placing.random, feature, position),
        ElementDef::List { elements, .. } => elements.iter().all(|inner| place_element(inner, position, rotation, waterlogging, placing)),
    }
}

/// `SingleEndPoolElement`: not below the land, nor inside it.
fn has_room<L: TemplateLevel>([x, y, z]: [i32; 3], placing: &Placing<L>) -> bool {
    y >= LOWEST_IN_THE_END
        && placing.ground.is_none_or(|ground| {
            let column = ground.column(x, z);
            [y + 2, y].into_iter().any(|y| column.block(y).is_some_and(BlockState::is_air))
        })
}

struct Single {
    template: TemplateId,
    legacy: bool,
    projection: Projection,
    processors: u16,
}

fn place_single<L: TemplateLevel>(single: &Single, position: [i32; 3], rotation: Rotation, waterlogging: bool, placing: &mut Placing<L>) -> bool {
    let list = processor_list(single.processors);
    let mut processors: Vec<&Processor> = Vec::with_capacity(list.len() + 3);
    if !single.legacy {
        processors.push(ignore_structure_blocks());
    }
    if !placing.keep_jigsaws {
        processors.push(&JIGSAW_REPLACEMENT);
    }
    processors.extend(list);
    if single.projection == Projection::TerrainMatching {
        processors.push(&TERRAIN_MATCHING);
    }
    if single.legacy {
        processors.push(ignore_structure_blocks_and_air());
    }
    let settings = PlaceSettings {
        mirror: Mirror::None,
        rotation,
        pivot: [0; 3],
        ignore_entities: false,
        bounding_box: Some(placing.chunk_bb),
        apply_waterlogging: waterlogging,
        known_shape: true,
        finalize_entities: true,
        processors,
    };
    let reference = placing.reference;
    place_in_world(single.template, position, reference, &settings, &mut placing.target(), UPDATE_KNOWN_SHAPE_CLIENTS)
}
