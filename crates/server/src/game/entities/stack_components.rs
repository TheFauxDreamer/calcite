use calcite_items::{ItemStack, Value};
use calcite_nbt::Tag;

use super::entity::{Behavior, Entity};
use super::hanging::painting;
use super::mob::{MobKind, mooshroom, rabbit, sheep, villager};
use super::projectile::can_break;

const CUSTOM_DATA: &str = "minecraft:custom_data";
const POTION_CONTENTS: &str = "minecraft:potion_contents";
const POTION_DURATION_SCALE: &str = "minecraft:potion_duration_scale";
const MOOSHROOM_VARIANT: &str = "minecraft:mooshroom/variant";
const RABBIT_VARIANT: &str = "minecraft:rabbit/variant";
const SHEEP_COLOR: &str = "minecraft:sheep/color";
const SHULKER_COLOR: &str = "minecraft:shulker/color";
const VILLAGER_VARIANT: &str = "minecraft:villager/variant";
const FROG_VARIANT: &str = "minecraft:frog/variant";
const HORSE_VARIANT: &str = "minecraft:horse/variant";
const LLAMA_VARIANT: &str = "minecraft:llama/variant";
const AXOLOTL_VARIANT: &str = "minecraft:axolotl/variant";

struct VariantComponents {
    variant: &'static str,
    sound: &'static str,
}

const PIG: VariantComponents = VariantComponents { variant: "minecraft:pig/variant", sound: "minecraft:pig/sound_variant" };
const COW: VariantComponents = VariantComponents { variant: "minecraft:cow/variant", sound: "minecraft:cow/sound_variant" };
const CHICKEN: VariantComponents = VariantComponents { variant: "minecraft:chicken/variant", sound: "minecraft:chicken/sound_variant" };


fn reference(stack: &ItemStack, component: &str) -> Option<u32> {
    match stack.component(component) {
        Some(Value::Reference(id)) => Some(*id),
        _ => None,
    }
}

fn enum_index(stack: &ItemStack, component: &str) -> Option<usize> {
    match stack.component(component) {
        Some(Value::Enum(index)) => Some(usize::from(*index)),
        _ => None,
    }
}

impl Entity {
    pub fn apply_stack_config(&mut self, stack: &ItemStack) {
        self.apply_components(stack);
        self.apply_entity_data(stack, false);
    }

    pub fn apply_operator_stack_config(&mut self, stack: &ItemStack) {
        self.apply_components(stack);
        self.apply_entity_data(stack, true);
    }

    pub fn apply_components(&mut self, stack: &ItemStack) {
        self.apply_kind_components(stack);
        self.name_from_stack(stack);
        if let Some(Value::Nbt(Tag::Compound(data))) = stack.component(CUSTOM_DATA) {
            self.custom_data = Some(Tag::Compound(data.clone()));
        }
    }

    fn apply_kind_components(&mut self, stack: &ItemStack) {
        let Behavior::Mob(mob) = &self.behavior else {
            if let Behavior::Painting(_) = self.behavior {
                painting::apply_stack(self, stack);
            }
            if let Behavior::Cushion(_) = self.behavior {
                super::cushion::apply_stack(self, stack);
            }
            self.apply_projectile_components(stack);
            return;
        };
        let names = match mob.kind {
            MobKind::Pig(_) => PIG,
            MobKind::Cow(_) => COW,
            MobKind::Chicken(_) => CHICKEN,
            MobKind::Mooshroom(_) => return self.apply_mooshroom_variant(stack),
            MobKind::Moobloom(_) | MobKind::Fnf(_) | MobKind::Aether(_) | MobKind::BetterEnd(_) => return,
            MobKind::Rabbit(_) => return self.apply_rabbit_variant(stack),
            MobKind::Sheep(_) => return self.apply_sheep_color(stack),
            MobKind::Villager(_) => return self.apply_villager_variant(stack),
            MobKind::Frog(_) => return self.apply_frog_variant(stack),
            MobKind::Equine(_) => return self.apply_horse_variant(stack),
            MobKind::Axolotl(_) => return self.apply_axolotl_variant(stack),
            MobKind::Fauna(_) => return super::mob::apply_fauna_components(self, stack),
            MobKind::Mannequin(_) => return super::mob::apply_mannequin_profile(self, stack),
            MobKind::Aquatic(_) => return super::mob::apply_fish_components(self, stack),
            MobKind::Golem(_) => {
                if let Some(color) = enum_index(stack, SHULKER_COLOR)
                    && super::mob::is_shulker(self)
                {
                    super::mob::set_shulker_color(&mut self.data, color as u8);
                }
                return;
            }
            MobKind::Hostile(_) => return super::mob::apply_sulfur_content(self, stack),
            MobKind::Nautilus(ref nautilus) => {
                if let Some(id) = reference(stack, super::mob::nautilus::VARIANT_COMPONENT).filter(|_| nautilus.zombie) {
                    super::mob::nautilus::set_variant_id(&mut self.data, id);
                }
                return;
            }
            MobKind::Zombie(_) => return self.apply_zombie_villager_variant(stack),
            MobKind::Raider(_) | MobKind::Guardian(_) | MobKind::Bat(_) | MobKind::Armadillo(_) | MobKind::Goat(_) | MobKind::Sniffer(_) | MobKind::Allay(_) | MobKind::Trader(_) | MobKind::Nether(_) | MobKind::HappyGhast(_) | MobKind::ArmorStand(_) => return,
        };
        let Some(variants) = mob.kind.variants() else {
            return;
        };
        if let Some(id) = reference(stack, names.variant) {
            variants.set_variant_id(&mut self.data, id);
        }
        if let Some(id) = reference(stack, names.sound) {
            variants.set_sound_id(&mut self.data, id);
        }
    }

    fn apply_projectile_components(&mut self, stack: &ItemStack) {
        match &mut self.behavior {
            Behavior::Projectile(projectile) => {
                if let Some(can_break) = can_break::of_item(stack) {
                    projectile.can_break = Some(can_break);
                }
            }
            Behavior::Arrow(arrow) => {
                if let Some(can_break) = can_break::of_item(stack) {
                    arrow.can_break = Some(can_break);
                }
            }
            Behavior::Cloud(cloud) => {
                if let Some(potion) = stack.component(POTION_CONTENTS) {
                    cloud.set_potion(&mut self.data, Some(potion.clone()));
                }
                if stack.component(POTION_DURATION_SCALE).is_some() {
                    cloud.duration_scale = stack.potion_duration_scale();
                }
            }
            _ => {}
        }
    }

    fn apply_mooshroom_variant(&mut self, stack: &ItemStack) {
        if let Some(variant) = enum_index(stack, MOOSHROOM_VARIANT) {
            mooshroom::set_variant(&mut self.data, variant);
        }
    }

    fn apply_rabbit_variant(&mut self, stack: &ItemStack) {
        if let Some(variant) = enum_index(stack, RABBIT_VARIANT).and_then(rabbit::variant_at) {
            rabbit::set_variant(self, variant);
        }
    }

    fn apply_sheep_color(&mut self, stack: &ItemStack) {
        if let Some(color) = enum_index(stack, SHEEP_COLOR) {
            sheep::set_color(&mut self.data, color);
        }
    }

    fn apply_frog_variant(&mut self, stack: &ItemStack) {
        if let Some(id) = reference(stack, FROG_VARIANT) {
            super::mob::set_frog_variant(&mut self.data, id);
        }
    }

    fn apply_horse_variant(&mut self, stack: &ItemStack) {
        if let Some(coat) = enum_index(stack, HORSE_VARIANT) {
            super::mob::equine::set_coat(self, coat as i32);
        }
        if let Some(variant) = enum_index(stack, LLAMA_VARIANT) {
            super::mob::equine::apply_llama_variant(self, variant as i32);
        }
    }

    fn apply_axolotl_variant(&mut self, stack: &ItemStack) {
        if let Some(variant) = enum_index(stack, AXOLOTL_VARIANT) {
            super::mob::set_axolotl_variant(&mut self.data, variant as i32);
        }
    }

    fn apply_villager_variant(&mut self, stack: &ItemStack) {
        if let Some(kind) = reference(stack, VILLAGER_VARIANT) {
            villager::set_type(&mut self.data, kind as i32);
        }
    }

    fn apply_zombie_villager_variant(&mut self, stack: &ItemStack) {
        if let Some(kind) = reference(stack, VILLAGER_VARIANT) {
            super::mob::zombie_villager::set_type(self, kind as i32);
        }
    }
}
