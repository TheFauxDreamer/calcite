//! `MoaType`: the kinds of moa, from the world's registry of them.

use std::sync::LazyLock;

use calcite_data::entry_id;
use calcite_items::{ItemStack, Patch};
use calcite_random::RandomSource;
use calcite_registries::{MOA_TYPES, elements};

pub const BLUE: &str = "aether:blue";

pub struct MoaType {
    pub id: String,
    egg: Option<u32>,
    eggs: i32,
    pub max_jumps: i32,
    pub speed: f32,
    chance: i32,
}

static TYPES: LazyLock<Vec<MoaType>> = LazyLock::new(|| {
    elements(MOA_TYPES)
        .iter()
        .map(|(id, value)| MoaType {
            id: id.clone(),
            egg: entry_id("minecraft:item", value.at(0).at(0).text()),
            eggs: value.at(0).field(1).map_or(1, |count| count.int()),
            max_jumps: value.at(1).int(),
            speed: value.at(2).float(),
            chance: value.at(3).int(),
        })
        .collect()
});

pub fn moa_type(id: &str) -> Option<&'static MoaType> {
    let bare = if id.contains(':') { None } else { Some(format!("minecraft:{id}")) };
    let id = bare.as_deref().unwrap_or(id);
    TYPES.iter().find(|kind| kind.id == id)
}

/// `AetherMoaTypes.getWeightedChance`, and the blue one where no type can be drawn.
pub fn random_type(random: &mut impl RandomSource) -> &'static str {
    let total: i32 = TYPES.iter().map(|kind| kind.chance).sum();
    if total <= 0 {
        return BLUE;
    }
    let mut drawn = random.next_int_bounded(total);
    for kind in TYPES.iter() {
        drawn -= kind.chance;
        if drawn < 0 {
            return &kind.id;
        }
    }
    BLUE
}

impl MoaType {
    pub fn egg(&self) -> Option<ItemStack> {
        Some(ItemStack::new(self.egg?, self.eggs, Patch::default()))
    }

    /// The type whose egg an item is.
    pub fn of_egg(item: u32) -> Option<&'static MoaType> {
        TYPES.iter().find(|kind| kind.egg == Some(item))
    }
}
