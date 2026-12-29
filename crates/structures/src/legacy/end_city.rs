use std::sync::atomic::{AtomicI32, Ordering};

use calcite_random::{LegacyRandom, RandomSource};

use crate::context::Context;
use calcite_worldgen::template::template_id;
use crate::generate::Stub;
use crate::geometry::{Mirror, Rotation, transform};
use crate::kind::PieceKind;
use crate::legacy::LegacyData;
use crate::piece::{Piece, PieceData, TemplatePiece, find_collision};

pub const PREFIX: &str = "minecraft:end_city/";
const MAX_GEN_DEPTH: i32 = 8;
const START_OFFSET: i32 = 7;
const MIN_START_Y: i32 = 60;
const FAT_TOWER_DEPTH: i32 = 7;
const SHIP_ODDS: i32 = 10;
const TOWER_BRIDGES: [(Rotation, [i32; 3]); 4] = [
    (Rotation::None, [1, -1, 0]),
    (Rotation::Clockwise90, [6, -1, 1]),
    (Rotation::CounterClockwise90, [0, -1, 5]),
    (Rotation::Clockwise180, [5, -1, 6]),
];
const FAT_TOWER_BRIDGES: [(Rotation, [i32; 3]); 4] = [
    (Rotation::None, [4, -1, 0]),
    (Rotation::Clockwise90, [12, -1, 4]),
    (Rotation::CounterClockwise90, [0, -1, 8]),
    (Rotation::Clockwise180, [8, -1, 12]),
];

#[derive(Clone, Copy)]
enum Section {
    HouseTower,
    Tower,
    TowerBridge,
    FatTower,
}

#[derive(Clone, Copy)]
struct Anchor {
    position: [i32; 3],
    rotation: Rotation,
    gen_depth: i32,
}

fn anchor(piece: &Piece) -> Anchor {
    let PieceData::Template(template) = &piece.data else {
        panic!("end city pieces are template pieces");
    };
    Anchor {
        position: template.position,
        rotation: template.rotation,
        gen_depth: piece.gen_depth,
    }
}

fn city_piece(name: &str, position: [i32; 3], rotation: Rotation, overwrite: bool) -> Piece {
    let id = template_id(&format!("{PREFIX}{name}"));
    let mut piece = TemplatePiece::new(id, position, rotation, Mirror::None, [0; 3]).with(LegacyData::EndCity { overwrite });
    piece.name = &piece.name[PREFIX.len()..];
    Piece::template(PieceKind::EndCityPiece, 0, piece)
}

fn attach(parent: Anchor, offset: [i32; 3], name: &str, rotation: Rotation, overwrite: bool) -> Piece {
    let mut child = city_piece(name, parent.position, rotation, overwrite);
    let [x, y, z] = transform(offset, Mirror::None, parent.rotation, [0; 3]);
    child.move_by(x, y, z);
    child
}

fn add(pieces: &mut Vec<Piece>, piece: Piece) -> Anchor {
    let anchor = anchor(&piece);
    pieces.push(piece);
    anchor
}

struct City<'r> {
    random: &'r mut LegacyRandom,
    ship_created: bool,
}

impl City<'_> {
    fn recursive_children(&mut self, section: Section, gen_depth: i32, parent: Anchor, offset: [i32; 3], pieces: &mut Vec<Piece>) -> bool {
        if gen_depth > MAX_GEN_DEPTH {
            return false;
        }
        let mut children = Vec::new();
        if !self.generate(section, gen_depth, parent, offset, &mut children) {
            return false;
        }
        let tag = self.random.next_int();
        for child in &mut children {
            child.gen_depth = tag;
            if find_collision(pieces, &child.bb).is_some_and(|hit| hit.gen_depth != parent.gen_depth) {
                return false;
            }
        }
        pieces.extend(children);
        true
    }

    fn generate(&mut self, section: Section, gen_depth: i32, parent: Anchor, offset: [i32; 3], pieces: &mut Vec<Piece>) -> bool {
        match section {
            Section::HouseTower => self.house_tower(gen_depth, parent, offset, pieces),
            Section::Tower => self.tower(gen_depth, parent, pieces),
            Section::TowerBridge => self.tower_bridge(gen_depth, parent, pieces),
            Section::FatTower => self.fat_tower(gen_depth, parent, pieces),
        }
    }

    fn house_tower(&mut self, gen_depth: i32, parent: Anchor, offset: [i32; 3], pieces: &mut Vec<Piece>) -> bool {
        if gen_depth > MAX_GEN_DEPTH {
            return false;
        }
        let rotation = parent.rotation;
        let mut last = add(pieces, attach(parent, offset, "base_floor", rotation, true));
        match self.random.next_int_bounded(3) {
            0 => {
                add(pieces, attach(last, [-1, 4, -1], "base_roof", rotation, true));
            }
            1 => {
                last = add(pieces, attach(last, [-1, 0, -1], "second_floor_2", rotation, false));
                last = add(pieces, attach(last, [-1, 8, -1], "second_roof", rotation, false));
                self.recursive_children(Section::Tower, gen_depth + 1, last, [0; 3], pieces);
            }
            _ => {
                last = add(pieces, attach(last, [-1, 0, -1], "second_floor_2", rotation, false));
                last = add(pieces, attach(last, [-1, 4, -1], "third_floor_2", rotation, false));
                last = add(pieces, attach(last, [-1, 8, -1], "third_roof", rotation, true));
                self.recursive_children(Section::Tower, gen_depth + 1, last, [0; 3], pieces);
            }
        }
        true
    }

    fn tower(&mut self, gen_depth: i32, parent: Anchor, pieces: &mut Vec<Piece>) -> bool {
        let rotation = parent.rotation;
        let base_x = 3 + self.random.next_int_bounded(2);
        let base_z = 3 + self.random.next_int_bounded(2);
        let mut last = add(pieces, attach(parent, [base_x, -3, base_z], "tower_base", rotation, true));
        last = add(pieces, attach(last, [0, 7, 0], "tower_piece", rotation, true));
        let mut bridge = if self.random.next_int_bounded(3) == 0 { Some(last) } else { None };
        let height = 1 + self.random.next_int_bounded(3);
        for floor in 0..height {
            last = add(pieces, attach(last, [0, 4, 0], "tower_piece", rotation, true));
            if floor < height - 1 && self.random.next_boolean() {
                bridge = Some(last);
            }
        }
        if let Some(bridge) = bridge {
            for (turn, offset) in TOWER_BRIDGES {
                if self.random.next_boolean() {
                    let start = add(pieces, attach(bridge, offset, "bridge_end", rotation.then(turn), true));
                    self.recursive_children(Section::TowerBridge, gen_depth + 1, start, [0; 3], pieces);
                }
            }
        } else if gen_depth != FAT_TOWER_DEPTH {
            return self.recursive_children(Section::FatTower, gen_depth + 1, last, [0; 3], pieces);
        }
        add(pieces, attach(last, [-1, 4, -1], "tower_top", rotation, true));
        true
    }

    fn tower_bridge(&mut self, gen_depth: i32, parent: Anchor, pieces: &mut Vec<Piece>) -> bool {
        let rotation = parent.rotation;
        let length = self.random.next_int_bounded(4) + 1;
        let mut first = attach(parent, [0, 0, -4], "bridge_piece", rotation, true);
        first.gen_depth = -1;
        let mut last = add(pieces, first);
        let mut next_y = 0;
        for _ in 0..length {
            if self.random.next_boolean() {
                last = add(pieces, attach(last, [0, next_y, -4], "bridge_piece", rotation, true));
                next_y = 0;
            } else {
                last = if self.random.next_boolean() {
                    add(pieces, attach(last, [0, next_y, -4], "bridge_steep_stairs", rotation, true))
                } else {
                    add(pieces, attach(last, [0, next_y, -8], "bridge_gentle_stairs", rotation, true))
                };
                next_y = 4;
            }
        }
        if !self.ship_created && self.random.next_int_bounded(SHIP_ODDS - gen_depth) == 0 {
            let ship_x = -8 + self.random.next_int_bounded(8);
            let ship_z = -70 + self.random.next_int_bounded(10);
            add(pieces, attach(last, [ship_x, next_y, ship_z], "ship", rotation, true));
            self.ship_created = true;
        } else if !self.recursive_children(Section::HouseTower, gen_depth + 1, last, [-3, next_y + 1, -11], pieces) {
            return false;
        }
        let mut end = attach(last, [4, next_y, 0], "bridge_end", rotation.then(Rotation::Clockwise180), true);
        end.gen_depth = -1;
        pieces.push(end);
        true
    }

    fn fat_tower(&mut self, gen_depth: i32, parent: Anchor, pieces: &mut Vec<Piece>) -> bool {
        let rotation = parent.rotation;
        let mut last = add(pieces, attach(parent, [-3, 4, -3], "fat_tower_base", rotation, true));
        last = add(pieces, attach(last, [0, 4, 0], "fat_tower_middle", rotation, true));
        let mut floor = 0;
        while floor < 2 && self.random.next_int_bounded(3) != 0 {
            last = add(pieces, attach(last, [0, 8, 0], "fat_tower_middle", rotation, true));
            for (turn, offset) in FAT_TOWER_BRIDGES {
                if self.random.next_boolean() {
                    let start = add(pieces, attach(last, offset, "bridge_end", rotation.then(turn), true));
                    self.recursive_children(Section::TowerBridge, gen_depth + 1, start, [0; 3], pieces);
                }
            }
            floor += 1;
        }
        add(pieces, attach(last, [-2, 8, -2], "fat_tower_top", rotation, true));
        true
    }
}

fn start_house_tower(random: &mut LegacyRandom, origin: [i32; 3], rotation: Rotation) -> Vec<Piece> {
    let mut pieces = Vec::new();
    let mut last = add(&mut pieces, city_piece("base_floor", origin, rotation, true));
    last = add(&mut pieces, attach(last, [-1, 0, -1], "second_floor_1", rotation, false));
    last = add(&mut pieces, attach(last, [-1, 4, -1], "third_floor_1", rotation, false));
    last = add(&mut pieces, attach(last, [-1, 8, -1], "third_roof", rotation, true));
    let mut city = City { random, ship_created: false };
    city.recursive_children(Section::Tower, 1, last, [0; 3], &mut pieces);
    pieces
}

/// One in so many End cities stands, for Better End, or 0 without the mod.
static STANDS_ONE_IN: AtomicI32 = AtomicI32::new(0);

/// Better End's `EndCityFeatureMixin`: draws for each city whether it stands at all, which moves every city's later
/// draws on too.
pub fn thin_out_end_cities(one_in: i32) {
    STANDS_ONE_IN.store(one_in, Ordering::Relaxed);
}

pub fn end_city<'g>(ctx: &mut Context) -> Option<Stub<'g>> {
    let one_in = STANDS_ONE_IN.load(Ordering::Relaxed);
    if one_in > 0 && ctx.random.next_int_bounded(one_in) != 0 {
        return None;
    }
    let [x, z] = [ctx.block_x(START_OFFSET), ctx.block_z(START_OFFSET)];
    if !ctx.could_valid_biome_exist_in_terrain_column(x, z) {
        return None;
    }
    let rotation = Rotation::random(&mut ctx.random);
    let start = ctx.lowest_y_in_5by5(x, z, rotation);
    if start[1] < MIN_START_Y {
        return None;
    }
    Some(Stub::new(start, move |ctx| start_house_tower(&mut ctx.random, start, rotation)))
}
