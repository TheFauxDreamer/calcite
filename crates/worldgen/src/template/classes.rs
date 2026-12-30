use std::sync::OnceLock;

use calcite_data::{Block, BlockState, Direction};

static BLOCK_CLASSES: &str = include_str!(concat!(env!("OUT_DIR"), "/block_classes.txt"));
static STATE_SHAPES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/state_shapes.bin"));
const FULL_SHAPE: u8 = 1;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LiquidContainer {
    None,
    Inert,
    Waterlogged,
    Slab,
    Unlit,
    /// Better End\'s crystals: takes the liquid and stays as it is.
    Swallows,
}

struct Classes {
    falling: Vec<Block>,
    liquid: Vec<LiquidContainer>,
    randomizable: Vec<u16>,
}

fn classes() -> &'static Classes {
    static CLASSES: OnceLock<Classes> = OnceLock::new();
    CLASSES.get_or_init(|| {
        let mut classes = Classes {
            falling: Vec::new(),
            liquid: vec![LiquidContainer::None; usize::from(u16::MAX)],
            randomizable: Vec::new(),
        };
        let block = |name: &str| Block::from_name(name).unwrap_or_else(|| panic!("{name} is not a block"));
        for line in BLOCK_CLASSES.lines() {
            let parts: Vec<&'static str> = line.split(' ').collect();
            match parts.as_slice() {
                ["falling", name] => classes.falling.push(block(name)),
                ["liquid", name, kind] => {
                    classes.liquid[usize::from(block(name).id())] = match *kind {
                        "inert" => LiquidContainer::Inert,
                        "waterlogged" => LiquidContainer::Waterlogged,
                        "slab" => LiquidContainer::Slab,
                        "unlit" => LiquidContainer::Unlit,
                        "swallowed" => LiquidContainer::Swallows,
                        other => panic!("{other} is not a liquid container kind"),
                    };
                }
                ["randomizable", name] => classes.randomizable.push(block_entity_type(name)),
                _ => panic!("unknown block class line {line}"),
            }
        }
        classes
    })
}

pub fn is_falling_block(block: Block) -> bool {
    classes().falling.contains(&block)
}

pub fn liquid_container(block: Block) -> LiquidContainer {
    classes().liquid[usize::from(block.id())]
}

fn block_entity_type(name: &str) -> u16 {
    let registry = calcite_data::registry("minecraft:block_entity_type").expect("block entity types are a registry");
    registry.id_of(name).unwrap_or_else(|| panic!("{name} is not a block entity type")) as u16
}

pub fn is_randomizable_container(block_entity_type: u16) -> bool {
    classes().randomizable.contains(&block_entity_type)
}

pub fn is_mob(entity_type: &str) -> bool {
    calcite_data::entity_type_id(entity_type).is_some_and(|id| calcite_data::entity_types()[id].mob)
}

pub fn is_full_shape(state: BlockState) -> bool {
    STATE_SHAPES[usize::from(state.id())] & FULL_SHAPE != 0
}

pub fn is_collision_face_full(state: BlockState, direction: Direction) -> bool {
    STATE_SHAPES[usize::from(state.id())] & 2 << direction as u8 != 0
}
