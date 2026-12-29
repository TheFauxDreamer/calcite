use std::sync::Mutex;

use calcite_data::{Block, identifier};
use calcite_nbt::{Compound, Tag};
use calcite_worldgen::tables::structures::load_processors;
use calcite_worldgen::template::{template, template_id};

use super::{Problem, Writer};
use super::element::{decode, encode};
use super::names::{LIQUID_SETTINGS, MIRRORS, OCEAN_RUIN_TYPES, PROJECTIONS, ROTATIONS, VERTICAL_PLACEMENTS, name_of, value_of};
use crate::aether::{GlowstonePortal, GlowstoneProperties, sets_pivot};
use crate::betterend::Weathering;
use crate::definition::{SavedProcessors, TemplateId};
use crate::geometry::{Mirror, Rotation};
use crate::jigsaw::{JigsawPiece, Junction};
use crate::kind::PieceKind;
use crate::legacy::LegacyData;
use crate::legacy::ruined_portal::PortalProperties;
use crate::legacy::{end_city, mansion};
use crate::piece::TemplatePiece;
use crate::tuning::legacy;

const PIVOT_KEYS: [&str; 3] = ["RX", "RY", "RZ"];

fn rotation_key(kind: PieceKind) -> &'static str {
    if kind == PieceKind::WeatheredTemplate {
        return "R";
    }
    if kind == PieceKind::RuinedPortal || kind.id().starts_with("aether:") { "Rotation" } else { "Rot" }
}

fn mirror_key(kind: PieceKind) -> Option<&'static str> {
    match kind {
        PieceKind::RuinedPortal | PieceKind::GlowstoneRuinedPortal => Some("Mirror"),
        PieceKind::WoodlandMansionPiece => Some("Mi"),
        PieceKind::WeatheredTemplate => Some("M"),
        _ => None,
    }
}

fn short_name_prefix(kind: PieceKind) -> &'static str {
    match kind {
        PieceKind::EndCityPiece => end_city::PREFIX,
        PieceKind::WoodlandMansionPiece => mansion::PREFIX,
        _ => "",
    }
}

pub fn save_template(kind: PieceKind, piece: &TemplatePiece, tag: &mut Writer) {
    let [x, y, z] = piece.position;
    tag.int("TPX", x);
    tag.int("TPY", y);
    tag.int("TPZ", z);
    tag.string("Template", piece.name);
    tag.string(rotation_key(kind), name_of(&ROTATIONS, piece.rotation));
    if let Some(key) = mirror_key(kind) {
        tag.string(key, name_of(&MIRRORS, piece.mirror));
    }
    match &piece.extra {
        LegacyData::Shipwreck { beached, height_adjusted } => {
            tag.boolean("isBeached", *beached);
            tag.boolean("height_adjusted", *height_adjusted);
        }
        LegacyData::OceanRuin { integrity, warm, large } => {
            tag.put("Integrity", Tag::Float(*integrity));
            tag.string("BiomeType", name_of(&OCEAN_RUIN_TYPES, *warm));
            tag.boolean("IsLarge", *large);
        }
        LegacyData::RuinedPortal { placement, properties } => {
            tag.string("VerticalPlacement", name_of(&VERTICAL_PLACEMENTS, *placement));
            let mut saved = Writer::default();
            saved.boolean("cold", properties.cold);
            saved.put("mossiness", Tag::Float(properties.mossiness));
            saved.boolean("air_pocket", properties.air_pocket);
            saved.boolean("overgrown", properties.overgrown);
            saved.boolean("vines", properties.vines);
            saved.boolean("replace_with_blackstone", properties.replace_with_blackstone);
            tag.put("Properties", Tag::Compound(saved.0));
        }
        LegacyData::AetherTemplate(processors) => {
            if sets_pivot(kind) {
                tag.put("RotationPivot", Tag::Long(block_pos_long(piece.pivot)));
            }
            tag.put("Processors", processors.tag.clone());
        }
        LegacyData::GlowstonePortal(GlowstonePortal { placement, properties }) => {
            tag.string("VerticalPlacement", name_of(&VERTICAL_PLACEMENTS, *placement));
            let mut saved = Writer::default();
            saved.put("mossiness", Tag::Float(properties.mossiness));
            saved.boolean("air_pocket", properties.air_pocket);
            saved.boolean("overgrown", properties.overgrown);
            saved.boolean("vines", properties.vines);
            saved.boolean("replace_with_holystone", properties.replace_with_holystone);
            tag.put("Properties", Tag::Compound(saved.0));
        }
        LegacyData::Weathered(weathering) => {
            for (key, value) in PIVOT_KEYS.into_iter().zip(piece.pivot) {
                tag.int(key, value);
            }
            tag.int("E", weathering.erosion);
            tag.boolean("C", weathering.cover);
            if let Some((block, index)) = weathering.broken {
                tag.string("B", block.name());
                tag.int("BI", index);
            }
        }
        LegacyData::EndCity { overwrite } => tag.boolean("OW", *overwrite),
        _ => {}
    }
}

fn template_named(name: &str) -> Option<TemplateId> {
    Some(template_id(name))
}

fn qualified(name: &str) -> String {
    if name.contains(':') { name.to_owned() } else { format!("minecraft:{name}") }
}

fn pivot(kind: PieceKind, id: TemplateId) -> [i32; 3] {
    match kind {
        PieceKind::Igloo => {
            let igloo = &legacy().igloo;
            [&igloo.top, &igloo.ladder, &igloo.laboratory]
                .into_iter()
                .find(|part| part.template.0 == id)
                .map_or([0; 3], |part| part.pivot)
        }
        PieceKind::ShipwreckPiece => legacy().shipwreck.pivot,
        PieceKind::RuinedPortal | PieceKind::GlowstoneRuinedPortal => {
            let [x, _, z] = template(id).size;
            [x / 2, 0, z / 2]
        }
        _ => [0; 3],
    }
}

fn block_pos_long([x, y, z]: [i32; 3]) -> i64 {
    (i64::from(x) & 0x3FF_FFFF) << 38 | (i64::from(z) & 0x3FF_FFFF) << 12 | i64::from(y) & 0xFFF
}

fn block_pos_of(value: i64) -> [i32; 3] {
    [(value >> 38) as i32, (value << 52 >> 52) as i32, (value << 26 >> 38) as i32]
}

/// The list a piece saved. The pieces share a few, so each is read once.
fn processors(tag: &Tag) -> Result<SavedProcessors, String> {
    static READ: Mutex<Vec<(Tag, SavedProcessors)>> = Mutex::new(Vec::new());
    let mut read = READ.lock().expect("no thread panics while it holds the read processors");
    if let Some((_, processors)) = read.iter().find(|(known, _)| known == tag) {
        return Ok(*processors);
    }
    let processors = load_processors(tag)?;
    read.push((tag.clone(), processors));
    Ok(processors)
}

fn extra(kind: PieceKind, tag: &Compound, problems: &mut Vec<Problem>) -> Option<LegacyData> {
    let flag = |key: &str| tag.boolean(key).unwrap_or(false);
    Some(match kind {
        PieceKind::ShipwreckPiece => LegacyData::Shipwreck { beached: flag("isBeached"), height_adjusted: flag("height_adjusted") },
        PieceKind::OceanRuin => LegacyData::OceanRuin {
            integrity: tag.float("Integrity").unwrap_or(0.0),
            warm: value_of(&OCEAN_RUIN_TYPES, tag.string("BiomeType")?)?,
            large: flag("IsLarge"),
        },
        PieceKind::RuinedPortal => {
            let saved = tag.compound("Properties")?;
            let properties = PortalProperties {
                cold: saved.boolean("cold")?,
                mossiness: saved.float("mossiness")?,
                air_pocket: saved.boolean("air_pocket")?,
                overgrown: saved.boolean("overgrown")?,
                vines: saved.boolean("vines")?,
                replace_with_blackstone: saved.boolean("replace_with_blackstone")?,
            };
            let placement = value_of(&VERTICAL_PLACEMENTS, tag.string("VerticalPlacement")?)?;
            LegacyData::RuinedPortal { placement, properties }
        }
        PieceKind::GlowstoneRuinedPortal => {
            let saved = tag.compound("Properties")?;
            let properties = GlowstoneProperties {
                mossiness: saved.float("mossiness")?,
                air_pocket: saved.boolean("air_pocket")?,
                overgrown: saved.boolean("overgrown")?,
                vines: saved.boolean("vines")?,
                replace_with_holystone: saved.boolean("replace_with_holystone")?,
            };
            let placement = value_of(&VERTICAL_PLACEMENTS, tag.string("VerticalPlacement")?)?;
            LegacyData::GlowstonePortal(GlowstonePortal { placement, properties })
        }
        _ if kind.id().starts_with("aether:") => match processors(tag.get("Processors")?) {
            Ok(processors) => LegacyData::AetherTemplate(processors),
            Err(message) => {
                problems.push(Problem::Error(message));
                return None;
            }
        },
        PieceKind::WeatheredTemplate => LegacyData::Weathered(Weathering {
            erosion: tag.int("E").unwrap_or(0),
            cover: tag.boolean("C").unwrap_or(true),
            broken: tag.string("B").and_then(identifier::parse).and_then(|id| Block::from_name(&id)).map(|block| (block, tag.int("BI").unwrap_or(0))),
        }),
        PieceKind::EndCityPiece => LegacyData::EndCity { overwrite: flag("OW") },
        _ => LegacyData::None,
    })
}

pub fn load_template(kind: PieceKind, tag: &Compound, problems: &mut Vec<Problem>) -> Option<TemplatePiece> {
    let prefix = short_name_prefix(kind);
    let stored = tag.string("Template").unwrap_or_default();
    let full = if prefix.is_empty() { qualified(stored) } else { format!("{prefix}{stored}") };
    let template = template_named(&full)?;
    let position = [tag.int("TPX").unwrap_or(0), tag.int("TPY").unwrap_or(0), tag.int("TPZ").unwrap_or(0)];
    // BCLib's piece reads what is not there as not turned.
    let turned = |key: &str| tag.string(key).or((kind == PieceKind::WeatheredTemplate).then_some("NONE"));
    let rotation: Rotation = value_of(&ROTATIONS, turned(rotation_key(kind))?)?;
    let mirror = match mirror_key(kind) {
        Some(key) => value_of(&MIRRORS, turned(key)?)?,
        None => Mirror::None,
    };
    if kind == PieceKind::WeatheredTemplate {
        let pivot = PIVOT_KEYS.map(|key| tag.int(key).unwrap_or(0));
        return Some(TemplatePiece::new(template, position, rotation, mirror, pivot).with(extra(kind, tag, problems)?));
    }
    let pivot = tag.long("RotationPivot").filter(|_| sets_pivot(kind)).map_or_else(|| pivot(kind, template), block_pos_of);
    let mut piece = TemplatePiece::new(template, position, rotation, mirror, pivot).with(extra(kind, tag, problems)?);
    piece.name = &piece.name[prefix.len()..];
    Some(piece)
}

pub fn save_jigsaw(jigsaw: &JigsawPiece, tag: &mut Writer) {
    let [x, y, z] = jigsaw.position;
    tag.int("PosX", x);
    tag.int("PosY", y);
    tag.int("PosZ", z);
    tag.int("ground_level_delta", jigsaw.ground_level_delta);
    tag.put("pool_element", Tag::Compound(encode(jigsaw.element)));
    tag.string("rotation", name_of(&ROTATIONS, jigsaw.rotation));
    let junctions = jigsaw
        .junctions
        .iter()
        .map(|junction| {
            let mut saved = Writer::default();
            saved.int("source_x", junction.source_x);
            saved.int("source_ground_y", junction.source_ground_y);
            saved.int("source_z", junction.source_z);
            saved.int("delta_y", junction.delta_y);
            saved.string("dest_proj", name_of(&PROJECTIONS, junction.dest_projection));
            Tag::Compound(saved.0)
        })
        .collect();
    tag.put("junctions", Tag::List(junctions));
    if !jigsaw.apply_waterlogging {
        tag.string("liquid_settings", name_of(&LIQUID_SETTINGS, false));
    }
}

pub fn load_jigsaw(tag: &Compound, problems: &mut Vec<Problem>) -> Option<JigsawPiece> {
    let read = decode(tag.get("pool_element")?);
    problems.extend(read.error.map(Problem::Error));
    let element = read.element?;
    let junctions = tag
        .list("junctions")
        .unwrap_or_default()
        .iter()
        .filter_map(|junction| match junction {
            Tag::Compound(junction) => Some(Junction {
                source_x: junction.int("source_x").unwrap_or(0),
                source_ground_y: junction.int("source_ground_y").unwrap_or(0),
                source_z: junction.int("source_z").unwrap_or(0),
                delta_y: junction.int("delta_y").unwrap_or(0),
                dest_projection: value_of(&PROJECTIONS, junction.string("dest_proj").unwrap_or_default())?,
            }),
            _ => None,
        })
        .collect();
    let apply_waterlogging = match tag.string("liquid_settings") {
        Some(name) => value_of(&LIQUID_SETTINGS, name)?,
        None => true,
    };
    Some(JigsawPiece {
        element,
        position: [tag.int("PosX").unwrap_or(0), tag.int("PosY").unwrap_or(0), tag.int("PosZ").unwrap_or(0)],
        rotation: value_of(&ROTATIONS, tag.string("rotation")?)?,
        ground_level_delta: tag.int("ground_level_delta").unwrap_or(0),
        junctions,
        apply_waterlogging,
    })
}
