//! Placing the pieces of The Aether's structures.

use std::sync::LazyLock;

use calcite_data::{Block, BlockState};
use calcite_lighting::light_dampening_into;
use calcite_lighting::pos::Direction as LightDirection;
use calcite_nbt::{Compound, Tag};
use calcite_random::RandomSource;
use calcite_worldgen::HeightmapKind;
use calcite_worldgen::feature::defs::{BlockId, BlockSet, PlacedId, RuleTestDef, TagId};
use calcite_worldgen::feature::{LevelReader, place_feature};
use calcite_worldgen::tables::structures::load_placed;
use calcite_worldgen::tags::BlockTag;
use calcite_worldgen::template::classes::is_collision_face_full;
use calcite_worldgen::template::processor::aether::AetherProcessor;
use calcite_worldgen::template::processor::rules::{Modifier, PosTest, Rule};
use calcite_worldgen::template::processor::{Processor, ignore_structure_blocks, ignore_structure_blocks_and_air, processor_list};
use calcite_worldgen::template::states::{value, with};
use calcite_worldgen::template::{PlaceSettings, TemplateLevel, template};
use calcite_worldgen::{block, state};

use crate::aether::GlowstonePortal;
use crate::definition::{AetherStructure, PortalPlacement};
use crate::geometry::{BoundingBox, java_round, random_horizontal, template_box};
use crate::kind::PieceKind;
use crate::legacy::LegacyData;
use crate::piece::{Piece, PieceData, TemplatePiece};
use crate::place::builder::{UPDATE_ALL, UPDATE_CLIENTS};
use crate::place::{Placing, template_piece};

const BRONZE_CHEST: &str = "aether:chests/dungeon/bronze/bronze_dungeon";
const SILVER_CHEST: &str = "aether:chests/dungeon/silver/silver_dungeon";
const BRONZE_REWARD: &str = "aether:chests/dungeon/bronze/bronze_dungeon_reward";
const SILVER_REWARD: &str = "aether:chests/dungeon/silver/silver_dungeon_reward";
const GOLD_REWARD: &str = "aether:chests/dungeon/gold/gold_dungeon_reward";
const VALKYRIE_QUEEN: &str = "aether:valkyrie_queen";

static AETHER_DIRT: LazyLock<BlockTag> = LazyLock::new(|| BlockTag::load("aether:aether_dirt"));
static HOLYSTONE: LazyLock<BlockTag> = LazyLock::new(|| BlockTag::load("aether:holystone"));
static ISLAND_BLOCKS: LazyLock<BlockTag> = LazyLock::new(|| BlockTag::load("aether:aether_island_blocks"));
static PORTAL_REPLACEABLE: LazyLock<BlockTag> = LazyLock::new(|| BlockTag::load("aether:ruined_portal_ground_replaceable"));

fn named(name: &str) -> Block {
    Block::from_name(name).unwrap_or_else(|| panic!("{name} is a block"))
}

fn double_drops(name: &str) -> BlockState {
    with(named(name).default_state(), "double_drops", "true")
}

pub fn post_process<L: TemplateLevel>(piece: &mut Piece, placing: &mut Placing<L>) {
    match piece.kind {
        PieceKind::LargeAercloud => aercloud(piece, placing),
        PieceKind::BronzeSurfaceRuins => surface_ruins(&piece.bb, placing),
        PieceKind::GumdropCave => gumdrop_cave(&piece.bb, placing),
        PieceKind::GlowstoneRuinedPortal => ruined_portal(piece, placing),
        _ => room(piece, placing),
    }
}

/// The template pieces, whose markers become chests.
fn room<L: TemplateLevel>(piece: &mut Piece, placing: &mut Placing<L>) {
    let PieceData::Template(TemplatePiece { template: id, position, rotation, mirror, pivot, extra: LegacyData::AetherTemplate(saved), .. }) = &piece.data else {
        return;
    };
    let kind = piece.kind;
    let bright = (kind == PieceKind::SilverBossRoom).then(|| bright_walls(template(*id).size));
    let settings = PlaceSettings {
        mirror: *mirror,
        rotation: *rotation,
        pivot: *pivot,
        ignore_entities: false,
        bounding_box: Some(placing.chunk_bb),
        apply_waterlogging: true,
        known_shape: false,
        finalize_entities: matches!(kind, PieceKind::BronzeBossRoom | PieceKind::SilverBossRoom | PieceKind::GoldBossRoom),
        processors: bright.iter().chain(processor_list(saved.list)).collect(),
    };
    let bb = template_box(*position, *rotation, *pivot, *mirror, template(*id).size);
    template_piece::post_process(*id, *position, &mut piece.bb, &settings, placing, &mut |marker, pos, placing| match kind {
        PieceKind::BronzeBossRoom => treasure_chest(placing, marker, pos, BRONZE_REWARD, "aether:bronze"),
        PieceKind::SilverBossRoom => treasure_chest(placing, marker, pos, SILVER_REWARD, "aether:silver"),
        PieceKind::GoldBossRoom => treasure_chest(placing, marker, pos, GOLD_REWARD, "aether:gold"),
        PieceKind::BronzeDungeonRoom => {
            placing.set_block(pos, BlockState::AIR, UPDATE_CLIENTS);
            if marker == "Chest" {
                chest_or_mimic(placing, pos, BRONZE_CHEST);
            }
        }
        PieceKind::SilverDungeonRoom if marker == "Chest" => {
            placing.set_block(pos, BlockState::AIR, UPDATE_CLIENTS);
            let x = bb.min_x + placing.random.next_int_bounded(bb.x_span());
            let z = bb.min_z + placing.random.next_int_bounded(bb.z_span());
            let moved = [x, pos[1], z];
            let at = if placing.chunk_bb.is_inside(moved) { moved } else { pos };
            silver_chest(placing, at);
        }
        _ => {}
    });
}

/// The rule `SilverBossRoom` puts before its list: some of the stone in the walls is lit.
fn bright_walls([x, y, z]: [i32; 3]) -> Processor {
    Processor::Rule(vec![Rule {
        input: RuleTestDef::RandomBlock(BlockId(named("aether:locked_angelic_stone")), 0.05),
        location: RuleTestDef::AlwaysTrue,
        position: PosTest::BorderBox { min: [0, 1, 0], max: [x - 1, y - 1, z - 1] },
        output: named("aether:locked_light_angelic_stone").default_state(),
        modifier: Modifier::Passthrough,
    }])
}

fn treasure_chest<L: TemplateLevel>(placing: &mut Placing<L>, marker: &str, pos: [i32; 3], loot_table: &'static str, kind: &str) {
    if marker != "Treasure Chest" {
        return;
    }
    let chest = [pos[0], pos[1] - 1, pos[2]];
    placing.set_loot_table(chest, loot_table);
    placing.level.set_block_entity_value(chest, "Kind", Tag::String(kind.to_owned()));
    placing.set_block(pos, BlockState::AIR, UPDATE_CLIENTS);
}

fn draws_chest<L: TemplateLevel>(placing: &mut Placing<L>) -> bool {
    placing.random.next_int_bounded(5) > 1
}

fn chest_or_mimic<L: TemplateLevel>(placing: &mut Placing<L>, pos: [i32; 3], loot_table: &'static str) {
    let chest = draws_chest(placing);
    place_chest(placing, pos, loot_table, chest);
}

/// The mod draws a facing it then leaves out.
fn silver_chest<L: TemplateLevel>(placing: &mut Placing<L>, pos: [i32; 3]) {
    let chest = draws_chest(placing);
    placing.random.next_int_bounded(4);
    place_chest(placing, pos, SILVER_CHEST, chest);
}

/// `StructurePiece.createChest`, for a chest or a mimic, which has no loot to set.
fn place_chest<L: TemplateLevel>(placing: &mut Placing<L>, pos: [i32; 3], loot_table: &'static str, chest: bool) {
    if chest {
        placing.chest_at(pos, loot_table, state!("minecraft:chest"));
    } else if placing.chunk_bb.is_inside(pos) && placing.level.block(pos).block() != block!("minecraft:chest") {
        placing.set_block(pos, named("aether:chest_mimic").default_state(), UPDATE_CLIENTS);
    }
}

fn aercloud<L: TemplateLevel>(piece: &mut Piece, placing: &mut Placing<L>) {
    let PieceData::Legacy(LegacyData::Aercloud(cloud)) = &mut piece.data else {
        return;
    };
    let blocks = cloud.blocks.provider;
    cloud.positions.retain(|&pos| {
        let state = blocks.state(placing.level, placing.random, pos);
        if !placing.chunk_bb.is_inside(pos) {
            return true;
        }
        if placing.level.is_empty_block(pos) {
            placing.set_block(pos, state, UPDATE_CLIENTS);
        }
        false
    });
}

/// `BronzeDungeonSurfaceRuins`: ragged walls along the edge of the box, over the dungeon's lobby.
fn surface_ruins<L: TemplateLevel>(bb: &BoundingBox, placing: &mut Placing<L>) {
    let ruins = Ruins::new(bb.min_y);
    for x in bb.min_x..=bb.max_x {
        ruins.column(placing, x, bb.min_z);
        ruins.column(placing, x, bb.max_z);
    }
    for z in bb.min_z + 1..bb.max_z {
        ruins.column(placing, bb.min_x, z);
        ruins.column(placing, bb.max_x, z);
    }
    if placing.chunk_bb.is_inside(bb.center()) {
        let [x, _, z] = placing.chunk_bb.center();
        let y = placing.level.height(HeightmapKind::OceanFloorWg, x, z);
        place_feature(placing.level, placing.random, flower_patch(), [x, y, z]);
    }
}

struct Ruins {
    bottom: i32,
    blocks: [(BlockState, i32); 2],
    tops: [(BlockState, i32); 4],
    bottoms: [(BlockState, i32); 4],
}

fn pick(states: &[(BlockState, i32)], random: &mut impl RandomSource) -> BlockState {
    let mut left = random.next_int_bounded(states.iter().map(|(_, weight)| weight).sum());
    for &(state, weight) in states {
        left -= weight;
        if left < 0 {
            return state;
        }
    }
    unreachable!("the draw is below the total weight")
}

impl Ruins {
    fn new(bottom: i32) -> Ruins {
        let [holystone, mossy] = [double_drops("aether:holystone"), double_drops("aether:mossy_holystone")];
        let slabs = |half: &str| ["aether:holystone_slab", "aether:mossy_holystone_slab"].map(|name| with(named(name).default_state(), "type", half));
        let mixed = |[slab, mossy_slab]: [BlockState; 2]| [(holystone, 6), (slab, 6), (mossy, 3), (mossy_slab, 3)];
        Ruins { bottom, blocks: [(holystone, 3), (mossy, 1)], tops: mixed(slabs("bottom")), bottoms: mixed(slabs("top")) }
    }

    fn column<L: TemplateLevel>(&self, placing: &mut Placing<L>, x: i32, z: i32) {
        if !placing.chunk_bb.is_inside([x, self.bottom, z]) {
            return;
        }
        let trimmed = (x + z) & 1 == 1 || placing.random.next_boolean();
        let trim = if trimmed { placing.random.next_int_bounded(4) + placing.random.next_int_bounded(4) + 1 } else { 0 };
        let height = (placing.random.next_int_bounded(2) - placing.random.next_int_bounded(2) - trim).max(-2);
        let surface = placing.level.height(HeightmapKind::OceanFloorWg, x, z);
        let ys = self.scan(placing, [x, surface, z], height);
        let mut last = ys.first().map(|y| y - 1);
        for y in ys {
            let below = last.replace(y).unwrap_or(y - 1);
            if y - below == 1 {
                self.place(placing, [x, y, z], &self.blocks);
                continue;
            }
            let tail: &[_] = if placing.level.block([x, y, z]).is_air() { &self.bottoms } else { &self.blocks };
            self.place(placing, [x, y, z], tail);
            let cap: &[_] = if placing.level.block([x, below + 1, z]).is_air() { &self.tops } else { &self.blocks };
            self.place(placing, [x, below + 1, z], cap);
        }
        let top: &[_] = if height < 1 { &self.blocks } else { &self.tops };
        self.place(placing, [x, surface + height, z], top);
    }

    fn place<L: TemplateLevel>(&self, placing: &mut Placing<L>, pos: [i32; 3], states: &[(BlockState, i32)]) {
        let state = pick(states, placing.random);
        placing.set_block(pos, state, UPDATE_ALL);
    }

    /// The heights of the wall in this column: near the surface all of them, and further down where the ground is open.
    fn scan<L: TemplateLevel>(&self, placing: &mut Placing<L>, [x, surface, z]: [i32; 3], height: i32) -> Vec<i32> {
        let sunk = java_round(f64::from(placing.random.next_float() * height as f32)) as i32;
        let island = |y: i32| ISLAND_BLOCKS.contains(placing.level.block([x, y, z]).block());
        (self.bottom - surface..height)
            .filter(|&dy| {
                let y = surface + dy;
                dy >= -4 || (island(y) || placing.level.block([x, y, z]).is_air()) && island(y - sunk)
            })
            .map(|dy| surface + dy)
            .collect()
    }
}

fn compound<const N: usize>(entries: [(&str, Tag); N]) -> Tag {
    let mut compound = Compound::new();
    for (key, value) in entries {
        compound.insert(key.to_owned(), value);
    }
    Tag::Compound(compound)
}

fn text(value: &str) -> Tag {
    Tag::String(value.to_owned())
}

/// `BronzeDungeonSurfaceRuins.MIXED_FLOWER_PATCH`: 24 tries of either flower.
fn flower_patch() -> PlacedId {
    static PATCH: LazyLock<PlacedId> = LazyLock::new(|| {
        let flower = |name: &str| compound([("data", text(name)), ("weight", Tag::Int(1))]);
        let spread = |reach: i32| {
            compound([("type", text("minecraft:trapezoid")), ("min", Tag::Int(-reach)), ("max", Tag::Int(reach)), ("plateau", Tag::Int(0))])
        };
        let flowers = compound([
            ("type", text("minecraft:weighted")),
            ("entries", Tag::List(vec![flower("aether:purple_flower"), flower("aether:white_flower")])),
        ]);
        let placement = vec![
            compound([("type", text("minecraft:count")), ("count", Tag::Int(24))]),
            compound([("type", text("minecraft:offset")), ("x", spread(7)), ("y", spread(3)), ("z", spread(7))]),
            compound([
                ("type", text("minecraft:block_predicate_filter")),
                ("predicate", compound([("type", text("minecraft:matching_block_tag")), ("tag", text("minecraft:air"))])),
            ]),
        ];
        let feature = compound([("type", text("minecraft:simple_block")), ("to_place", flowers)]);
        load_placed(&compound([("feature", feature), ("placement", Tag::List(placement))])).expect("the flower patch is a placed feature")
    });
    *PATCH
}

/// `GoldStubCave`: a hollow like an ore vein's shape, dug out of the island's ground.
fn gumdrop_cave<L: TemplateLevel>(bb: &BoundingBox, placing: &mut Placing<L>) {
    const LENGTH: i32 = 30;
    const REACH: f64 = LENGTH as f64 / 8.0;
    let floor = |value: f64| value.floor() as i32;
    let square = |value: f64| value * value;
    let angle = f64::from(placing.random.next_float() * std::f32::consts::PI);
    let [center_x, center_y, center_z] = bb.center().map(f64::from);
    let [sin, cos] = [f64::from(calcite_java::mth::sin(angle)) * REACH, f64::from(calcite_java::mth::cos(angle)) * REACH];
    let lower_y = center_y + f64::from(placing.random.next_int_bounded(3)) + 2.0;
    let upper_y = center_y + f64::from(placing.random.next_int_bounded(3)) + 2.0;
    let (lower, upper) = ([center_x + sin, lower_y, center_z + cos], [center_x - sin, upper_y, center_z - cos]);
    for step in 0..=LENGTH {
        let along = f64::from(step) / 30.0;
        let [x, y, z] = [0, 1, 2].map(|axis| lower[axis] + (upper[axis] - lower[axis]) * along);
        let magnitude = placing.random.next_double() * 30.0 / 16.0;
        let width = ((calcite_math::sin(along * f64::from(std::f32::consts::PI)) + 1.0) * magnitude + 1.0) / 2.0;
        for block_x in floor(x - width)..=floor(x + width) {
            let dx = square((f64::from(block_x) + 0.5 - x) / width);
            if dx >= 1.0 {
                continue;
            }
            for block_y in floor(y - width)..=floor(y + width) {
                let dy = square((f64::from(block_y) + 0.5 - y) / width);
                if dx + dy >= 1.0 {
                    continue;
                }
                for block_z in floor(z - width)..=floor(z + width) {
                    let dz = square((f64::from(block_z) + 0.5 - z) / width);
                    let pos = [block_x, block_y, block_z];
                    if dx + dy + dz < 1.0 {
                        let ground = placing.level.block(pos).block();
                        if AETHER_DIRT.contains(ground) || HOLYSTONE.contains(ground) {
                            placing.set_block(pos, BlockState::AIR, UPDATE_CLIENTS);
                        }
                    }
                }
            }
        }
    }
}

pub fn after_place<L: TemplateLevel>(structure: &AetherStructure, (pieces, whole): (&[Piece], BoundingBox), placing: &mut Placing<L>) {
    match structure {
        AetherStructure::GoldDungeon(def) => {
            for piece in pieces {
                match piece.kind {
                    PieceKind::GoldIsland => golden_oaks(&piece.bb, def.island_foliage, placing),
                    PieceKind::GoldStub => golden_oaks(&piece.bb, def.stub_foliage, placing),
                    _ => {}
                }
            }
        }
        AetherStructure::SilverDungeon(_) => bound_queen(pieces, &whole, placing),
        _ => {}
    }
}

/// Tells the queen how far her dungeon reaches: `SilverDungeonStructure.afterPlace` in a level already running, and
/// `ValkyrieQueen.finalizeSpawn` in one being generated.
fn bound_queen<L: TemplateLevel>(pieces: &[Piece], whole: &BoundingBox, placing: &mut Placing<L>) {
    let corners = |bb: &BoundingBox, over: i32| [[bb.min_x, bb.min_y, bb.min_z], [bb.max_x + over, bb.max_y + over, bb.max_z + over]].map(|corner| corner.map(f64::from));
    if placing.level.is_server_level() {
        if let Some(bb) = BoundingBox::encapsulating(pieces.iter().map(|piece| &piece.bb)) {
            placing.level.bound_queens(corners(&placing.chunk_bb, 0), corners(&bb, 1));
        }
        return;
    }
    const BOUNDS: [[&str; 3]; 2] = [["DungeonBoundsMinX", "DungeonBoundsMinY", "DungeonBoundsMinZ"], ["DungeonBoundsMaxX", "DungeonBoundsMaxY", "DungeonBoundsMaxZ"]];
    for queen in placing.entities.iter_mut().filter(|entity| entity.kind == VALKYRIE_QUEEN) {
        if whole.is_inside(queen.position.map(|value| value.floor() as i32)) {
            for (key, value) in BOUNDS.into_iter().flatten().zip(corners(whole, 1).into_iter().flatten()) {
                queen.tag.insert(key.to_owned(), Tag::Double(value));
            }
        }
    }
}

fn golden_oaks<L: TemplateLevel>(bb: &BoundingBox, foliage: PlacedId, placing: &mut Placing<L>) {
    let chunk = placing.chunk_bb;
    let min_y = bb.min_y + (f64::from(bb.max_y - bb.min_y) * 0.75).floor() as i32;
    for x in chunk.min_x.max(bb.min_x)..chunk.max_x.min(bb.max_x) {
        for z in chunk.min_z.max(bb.min_z)..chunk.max_z.min(bb.max_z) {
            let ground = (min_y + 1..=bb.max_y).rev().find(|&y| AETHER_DIRT.contains(placing.level.block([x, y, z]).block()));
            if let Some(y) = ground {
                place_feature(placing.level, placing.random, foliage, [x, y + 1, z]);
            }
        }
    }
}

/// `GlowstoneRuinedPortalPiece`: vanilla's ruined portal, in ground of the Aether's.
fn ruined_portal<L: TemplateLevel>(piece: &mut Piece, placing: &mut Placing<L>) {
    let PieceData::Template(portal) = &piece.data else {
        return;
    };
    let LegacyData::GlowstonePortal(glowstone) = &portal.extra else {
        return;
    };
    let bb = template_box(portal.position, portal.rotation, portal.pivot, portal.mirror, template(portal.template).size);
    if !placing.chunk_bb.is_inside(bb.center()) {
        return;
    }
    placing.chunk_bb.encapsulate(&bb);
    let properties = &glowstone.properties;
    let ignore = if properties.air_pocket { ignore_structure_blocks() } else { ignore_structure_blocks_and_air() };
    let [surface, age, drops, holystone] = [
        AetherProcessor::SurfaceRule,
        AetherProcessor::GlowstonePortalAge { mossiness: properties.mossiness },
        AetherProcessor::DoubleDrops,
        AetherProcessor::HolystoneReplace,
    ]
    .map(Processor::Aether);
    let protected = Processor::Protected(BlockSet { tag: Some(TagId::named("minecraft:features_cannot_replace")), blocks: &[] });
    let mut processors = vec![ignore, &surface, &age, &drops, &protected];
    if properties.replace_with_holystone {
        processors.push(&holystone);
    }
    let settings = PlaceSettings {
        mirror: portal.mirror,
        rotation: portal.rotation,
        pivot: portal.pivot,
        ignore_entities: false,
        bounding_box: Some(placing.chunk_bb),
        apply_waterlogging: true,
        known_shape: false,
        finalize_entities: false,
        processors,
    };
    template_piece::post_process(portal.template, portal.position, &mut piece.bb, &settings, placing, &mut |_, _, _| {});
    Burial { portal: glowstone, bb: piece.bb, grass: named("aether:aether_grass_block") }.run(placing);
}

struct Burial<'p> {
    portal: &'p GlowstonePortal,
    bb: BoundingBox,
    grass: Block,
}

const GRASS_BY_DISTANCE: [f32; 14] = [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.9, 0.9, 0.8, 0.7, 0.6, 0.4, 0.2];
const DEEPEST_COLUMN: i32 = 8;
const OPAQUE: u8 = 15;
const FULL_FLUID: u8 = 8;

impl Burial<'_> {
    fn run<L: TemplateLevel>(&self, placing: &mut Placing<L>) {
        self.spread_grass(placing);
        let bb = &self.bb;
        for x in bb.min_x + 1..bb.max_x {
            for z in bb.min_z + 1..bb.max_z {
                if placing.level.block([x, bb.min_y, z]).block() == self.grass {
                    self.bury_column(placing, [x, bb.min_y - 1, z]);
                }
            }
        }
        let properties = &self.portal.properties;
        if !properties.vines && !properties.overgrown {
            return;
        }
        for z in bb.min_z..=bb.max_z {
            for y in bb.min_y..=bb.max_y {
                for x in bb.min_x..=bb.max_x {
                    if properties.vines {
                        self.vines(placing, [x, y, z]);
                    }
                    if properties.overgrown {
                        self.leaves_above(placing, [x, y, z]);
                    }
                }
            }
        }
    }

    fn spread_grass<L: TemplateLevel>(&self, placing: &mut Placing<L>) {
        let follows_surface = self.portal.placement != PortalPlacement::PartlyBuried;
        let heightmap = crate::aether::portal_heightmap(self.portal.placement);
        let [center_x, _, center_z] = self.bb.center();
        let reach = GRASS_BY_DISTANCE.len() as i32;
        let width = (self.bb.x_span() + self.bb.z_span()) / 2;
        let extra = placing.random.next_int_bounded((8 - width / 2).max(1));
        for x in center_x - reach..=center_x + reach {
            for z in center_z - reach..=center_z + reach {
                let distance = ((x - center_x).abs() + (z - center_z).abs() + extra).max(0);
                if distance >= reach || placing.random.next_double() >= f64::from(GRASS_BY_DISTANCE[distance as usize]) {
                    continue;
                }
                let surface = placing.level.height(heightmap, x, z) - 1;
                let y = if follows_surface { surface } else { self.bb.min_y.min(surface) };
                if (y - self.bb.min_y).abs() <= 3 && PORTAL_REPLACEABLE.contains(placing.level.block([x, y, z]).block()) {
                    self.dirt_or_grass(placing, [x, y, z]);
                    if self.portal.properties.overgrown {
                        self.leaves_above(placing, [x, y, z]);
                    }
                    self.bury_column(placing, [x, y - 1, z]);
                }
            }
        }
    }

    fn bury_column<L: TemplateLevel>(&self, placing: &mut Placing<L>, [x, mut y, z]: [i32; 3]) {
        self.dirt_or_grass(placing, [x, y, z]);
        let mut left = DEEPEST_COLUMN;
        while left > 0 && placing.random.next_float() < 0.5 {
            y -= 1;
            left -= 1;
            self.dirt_or_grass(placing, [x, y, z]);
        }
    }

    /// The surface rule the mod asks here gives the same grass.
    fn dirt_or_grass<L: TemplateLevel>(&self, placing: &mut Placing<L>, pos: [i32; 3]) {
        let grass = with(self.grass.default_state(), "double_drops", "true");
        if stays_grass(placing.level, grass, pos) {
            placing.set_block(pos, grass, UPDATE_ALL);
            self.plant(placing, [pos[0], pos[1] + 1, pos[2]]);
        } else {
            placing.set_block(pos, double_drops("aether:aether_dirt"), UPDATE_ALL);
        }
    }

    fn plant<L: TemplateLevel>(&self, placing: &mut Placing<L>, pos: [i32; 3]) {
        let kind = placing.random.next_int_bounded(50);
        if placing.random.next_int_bounded(100) >= 20 || !placing.level.is_empty_block(pos) {
            return;
        }
        let [x, y, z] = pos;
        if kind < 5 && AETHER_DIRT.contains(placing.level.block([x, y - 1, z]).block()) {
            let flower = if placing.random.next_boolean() { "aether:purple_flower" } else { "aether:white_flower" };
            placing.set_block(pos, named(flower).default_state(), UPDATE_CLIENTS);
        } else if placing.random.next_int_bounded(50) > 5 {
            placing.set_block(pos, state!("minecraft:short_grass"), UPDATE_CLIENTS);
        } else {
            placing.set_block(pos, state!("minecraft:tall_grass[half=lower]"), UPDATE_CLIENTS);
            placing.set_block([x, y + 1, z], state!("minecraft:tall_grass[half=upper]"), UPDATE_CLIENTS);
        }
    }

    fn leaves_above<L: TemplateLevel>(&self, placing: &mut Placing<L>, [x, y, z]: [i32; 3]) {
        if placing.random.next_float() < 0.5 && placing.level.block([x, y, z]).block() == self.grass && placing.level.block([x, y + 1, z]).is_air() {
            placing.set_block([x, y + 1, z], state!("minecraft:jungle_leaves[persistent=true]"), UPDATE_ALL);
        }
    }

    fn vines<L: TemplateLevel>(&self, placing: &mut Placing<L>, pos: [i32; 3]) {
        let state = placing.level.block(pos);
        if state.is_air() || state.block() == block!("minecraft:vine") {
            return;
        }
        let direction = random_horizontal(placing.random);
        let neighbor = direction.relative(pos);
        if placing.level.block(neighbor).is_air() && is_collision_face_full(state, direction) {
            placing.set_block(neighbor, with(state!("minecraft:vine"), direction.opposite().name(), "true"), UPDATE_ALL);
        }
    }
}

/// `SpreadingSnowyBlock.canStayAlive`.
fn stays_grass(level: &impl LevelReader, grass: BlockState, [x, y, z]: [i32; 3]) -> bool {
    let above = level.block([x, y + 1, z]);
    if above.block() == block!("minecraft:snow") && value(above, "layers") == Some("1") {
        return true;
    }
    above.fluid().amount() != FULL_FLUID && light_dampening_into(grass, above, LightDirection::Up) < OPAQUE
}
