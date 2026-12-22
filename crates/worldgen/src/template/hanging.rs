use calcite_data::Direction;
use calcite_nbt::{Compound, Tag};

use crate::template::geometry::{Mirror, Rotation};

const FRAME_FACING: &str = "Facing";
const PAINTING_FACING: &str = "facing";
const QUARTER_TURN: f32 = 90.0;
const HALF_TURN: f32 = 180.0;
const FULL_TURN: f32 = 360.0;
const X_AXIS: usize = 0;
const Z_AXIS: usize = 2;
const FLAT_ORDER: [Direction; 4] = [Direction::South, Direction::West, Direction::North, Direction::East];
/// `HangingEntity.DATA_DIRECTION`'s default.
const DEFAULT_DIRECTION: Direction = Direction::South;
/// Marks a placed hanging entity whose direction ends at its default after passing through others. Java loads the
/// template's direction and then turns the entity, each step setting the synched direction, so it goes to clients as
/// changed; here the tag holds only the end, so the spawn sets it changed again (`keep_placed_yaw`).
pub const TURNED_BACK: &str = "calcite:turned_back";

#[derive(Clone, Copy)]
enum Hanger {
    Frame,
    Painting,
}

impl Hanger {
    fn of(kind: &str) -> Option<Hanger> {
        match kind {
            "minecraft:item_frame" | "minecraft:glow_item_frame" => Some(Hanger::Frame),
            "minecraft:painting" => Some(Hanger::Painting),
            _ => None,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Hanger::Frame => FRAME_FACING,
            Hanger::Painting => PAINTING_FACING,
        }
    }

    fn order(self) -> &'static [Direction] {
        match self {
            Hanger::Frame => &Direction::ALL,
            Hanger::Painting => &FLAT_ORDER,
        }
    }

    fn read(self, tag: &Compound) -> Direction {
        let value = tag.get(self.key()).and_then(Tag::byte_value).map(i32::from);
        match self {
            Hanger::Frame => Direction::ALL[(value.unwrap_or(0) % 6).unsigned_abs() as usize],
            Hanger::Painting => value.map_or(Direction::South, |value| FLAT_ORDER[(value % 4).unsigned_abs() as usize]),
        }
    }

    fn encode(self, direction: Direction) -> i8 {
        self.order().iter().position(|&known| known == direction).expect("a painting faces sideways") as i8
    }

    fn snapped_yaw(self, rotated_yaw: f32, mirrored_yaw: f32, yaw: f32) -> f32 {
        match self {
            Hanger::Frame => rotated_yaw + (mirrored_yaw - yaw),
            Hanger::Painting => yaw,
        }
    }
}

fn wrap_degrees(degrees: f32) -> f32 {
    let mut wrapped = degrees % FULL_TURN;
    if wrapped >= HALF_TURN {
        wrapped -= FULL_TURN;
    }
    if wrapped < -HALF_TURN {
        wrapped += FULL_TURN;
    }
    wrapped
}

fn facing_yaw(direction: Direction) -> f32 {
    FLAT_ORDER.iter().position(|&known| known == direction).map_or(0.0, |index| index as f32 * QUARTER_TURN)
}

fn turn_delta(rotation: Rotation) -> f32 {
    match rotation {
        Rotation::None => 0.0,
        Rotation::Clockwise180 => HALF_TURN,
        Rotation::CounterClockwise90 => QUARTER_TURN,
        Rotation::Clockwise90 => 3.0 * QUARTER_TURN,
    }
}

fn mirror_rotation(mirror: Mirror, direction: Direction) -> Rotation {
    match (mirror, direction.axis()) {
        (Mirror::LeftRight, Z_AXIS) | (Mirror::FrontBack, X_AXIS) => Rotation::Clockwise180,
        _ => Rotation::None,
    }
}

fn rotate(direction: Direction, yaw: f32, rotation: Rotation) -> (Direction, f32, f32) {
    let (direction, yaw) = if direction.is_horizontal() {
        let turned = rotation.rotate(direction);
        (turned, facing_yaw(turned))
    } else {
        (direction, yaw)
    };
    (direction, yaw, wrap_degrees(yaw) + turn_delta(rotation))
}

/// Friends & Foes' placement of a processed piece's entities: the mirror turns the frame first, then the rotation, and
/// the yaw is the mirrored yaw plus the yaw between the two, less the rotated yaw.
pub fn turn_mirrored_first(kind: &str, tag: &mut Compound, mirror: Mirror, rotation: Rotation) -> Option<f32> {
    let hanger = Hanger::of(kind)?;
    let loaded = hanger.read(tag);
    let (mirrored, between, mirrored_yaw) = rotate(loaded, facing_yaw(loaded), mirror_rotation(mirror, loaded));
    let (rotated, yaw, rotated_yaw) = rotate(mirrored, between, rotation);
    tag.insert(hanger.key().to_owned(), Tag::Byte(hanger.encode(rotated)));
    mark_turned_back(tag, [loaded, mirrored, rotated]);
    Some(match hanger {
        Hanger::Frame => mirrored_yaw + (between - rotated_yaw),
        Hanger::Painting => yaw,
    })
}

pub fn turn(kind: &str, tag: &mut Compound, mirror: Mirror, rotation: Rotation) -> Option<f32> {
    let hanger = Hanger::of(kind)?;
    let loaded = hanger.read(tag);
    let (rotated, yaw, rotated_yaw) = rotate(loaded, facing_yaw(loaded), rotation);
    let (mirrored, yaw, mirrored_yaw) = rotate(rotated, yaw, mirror_rotation(mirror, rotated));
    tag.insert(hanger.key().to_owned(), Tag::Byte(hanger.encode(mirrored)));
    mark_turned_back(tag, [loaded, rotated, mirrored]);
    Some(hanger.snapped_yaw(rotated_yaw, mirrored_yaw, yaw))
}

/// `steps` are the direction as loaded, after the first turn and at the end.
fn mark_turned_back(tag: &mut Compound, steps: [Direction; 3]) {
    if steps[2] == DEFAULT_DIRECTION && steps.iter().any(|&step| step != DEFAULT_DIRECTION) {
        tag.insert(TURNED_BACK.to_owned(), Tag::Byte(1));
    }
}
