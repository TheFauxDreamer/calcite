use calcite_data::effect_ids::{HASTE, JUMP_BOOST, REGENERATION, RESISTANCE, SPEED, STRENGTH};
use calcite_data::{identifier, mob_effects};
use calcite_items::Value;
use calcite_nbt::{Compound, Tag};

use super::components::{Collected, ItemView};
use super::container::implicit_name;
use super::decorated::name_value;
use super::{custom_name, lock};
use crate::game::component::{self, Component};

const CUSTOM_NAME_COMPONENT: &str = "minecraft:custom_name";
pub const BEACON_EFFECTS: [&[usize]; 4] = [&[SPEED, HASTE], &[RESISTANCE, JUMP_BOOST], &[STRENGTH], &[REGENERATION]];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Beacon {
    pub name: Option<Box<Component>>,
    pub lock: Option<Value>,
    pub primary: Option<usize>,
    pub secondary: Option<usize>,
    pub levels: i32,
    pub beam: bool,
    pub checking: bool,
    pub last_check_y: Option<i32>,
}

/// The tier an effect is a beacon's power at, from 0, with the powers mods add (F&F's reach, at the first).
pub fn effect_tier(effect: usize) -> Option<usize> {
    BEACON_EFFECTS.iter().position(|tier| tier.contains(&effect)).or_else(|| crate::modded::friendsandfoes::effects::beacon_tier(effect))
}

pub fn valid_effect(effect: usize) -> bool {
    effect_tier(effect).is_some()
}

fn load_effect(tag: &Compound, key: &str) -> Option<usize> {
    let Tag::String(name) = tag.get(key)? else {
        return None;
    };
    let full = identifier::parse(name)?;
    mob_effects().iter().position(|effect| effect.name == full).filter(|&effect| valid_effect(effect))
}

impl Beacon {
    pub fn load(&self, tag: &Compound) -> Beacon {
        Beacon {
            name: custom_name(tag, "CustomName"),
            lock: lock::load(tag),
            primary: load_effect(tag, "primary_effect"),
            secondary: load_effect(tag, "secondary_effect"),
            ..self.clone()
        }
    }

    pub fn apply_implicit(&mut self, view: &mut ItemView) {
        self.name = implicit_name(view);
        self.lock = lock::apply(view);
    }

    pub fn collect_implicit(&self, out: &mut Collected) {
        out.set(CUSTOM_NAME_COMPONENT, self.name.as_deref().map(name_value));
        lock::collect(out, self.lock.as_ref());
    }

    pub fn save(&self, tag: &mut Compound) {
        for (key, effect) in [("primary_effect", self.primary), ("secondary_effect", self.secondary)] {
            if let Some(effect) = effect {
                tag.insert(key.to_owned(), Tag::String(mob_effects()[effect].name.to_owned()));
            }
        }
        tag.insert("Levels".to_owned(), Tag::Int(self.levels));
        lock::save(self.lock.as_ref(), tag);
        if let Some(name) = &self.name {
            tag.insert("CustomName".to_owned(), component::encode(name));
        }
    }
}
