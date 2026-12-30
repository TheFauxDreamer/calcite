//! `NBTPiece`: a template that wears down, which no structure of this version makes, but which an older world may have.

use calcite_nbt::{Compound, Tag};
use calcite_worldgen::template::{template, template_id, template_name};

use super::position;
use crate::definition::TemplateId;
use crate::geometry::{BoundingBox, Mirror, Rotation, template_box};
use crate::save::Writer;

const ROTATIONS: [Rotation; 4] = [Rotation::None, Rotation::Clockwise90, Rotation::Clockwise180, Rotation::CounterClockwise90];
const MIRRORS: [Mirror; 3] = [Mirror::None, Mirror::LeftRight, Mirror::FrontBack];

pub struct NbtPiece {
    pub template: TemplateId,
    pub rotation: Rotation,
    pub mirror: Mirror,
    pub position: [i32; 3],
    pub erosion: i32,
    pub cover: bool,
}

fn ordinal<T: PartialEq>(values: &[T], value: &T) -> i32 {
    values.iter().position(|each| each == value).expect("every value is listed") as i32
}

impl NbtPiece {
    pub fn bounding_box(&self) -> BoundingBox {
        template_box(self.position, self.rotation, [0; 3], self.mirror, template(self.template).size)
    }

    pub fn save(&self, tag: &mut Writer) {
        tag.string("structureID", template_name(self.template));
        tag.int("rotation", ordinal(&ROTATIONS, &self.rotation));
        tag.int("mirror", ordinal(&MIRRORS, &self.mirror));
        tag.int("erosion", self.erosion);
        tag.put("pos", Tag::IntArray(self.position.to_vec()));
        tag.boolean("cover", self.cover);
    }

    pub fn load(tag: &Compound) -> Option<NbtPiece> {
        let index = |key: &str| usize::try_from(tag.int(key).unwrap_or(0)).ok();
        Some(NbtPiece {
            template: template_id(tag.string("structureID").unwrap_or_default()),
            rotation: *ROTATIONS.get(index("rotation")?)?,
            mirror: *MIRRORS.get(index("mirror")?)?,
            position: position(tag, "pos"),
            erosion: tag.int("erosion").unwrap_or(0),
            cover: tag.boolean("cover").unwrap_or(false),
        })
    }
}
