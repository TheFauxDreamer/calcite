//! Global loot modifiers, as NeoForge has them and Nitrogen brings them to Fabric (`LootTableModificationAPI`): run on
//! what each table, nested ones too, gives. And The Aether's own: `RemoveSeedsModifier`, `EnchantedGrassModifier`,
//! `DoubleDropsModifier`, `PigDropsModifier` and `GlovesLootModifier`. A build without the mod has none.

use calcite_data::entry_id;
use calcite_items::enchanting::{is_primary_item, min_cost};
use calcite_items::{ItemStack, Patch, Value};

use crate::conditions::test;
use crate::context::LootContext;
use crate::functions::enchant_item;
use crate::random::LootRandom;
use crate::{EntityTarget, LootCondition, current};

const ITEMS: &str = "minecraft:item";
const BIOMES: &str = "minecraft:worldgen/biome";
const ENCHANTMENTS: &str = "minecraft:enchantment";
const ENTITY_TYPES: &str = "minecraft:entity_type";
/// `LootTableModificationAPI.UNKNOWN_TABLE_ID`.
const UNKNOWN_TABLE: &str = "nitrogen_internals:unknown";
const GLOVES_CHANCE: i32 = 4;
const PIG_DROPS_CHANCE: i32 = 4;
/// The asset among an `equippable` component's fields.
const ASSET_ID_FIELD: usize = 2;

pub struct GlobalModifier {
    pub conditions: Vec<LootCondition>,
    pub kind: ModifierKind,
}

pub enum ModifierKind {
    RemoveSeeds,
    EnchantedGrass(u32),
    DoubleDrops,
    PigDrops,
    Gloves { item: u32, patch: Patch, material: Box<str> },
}

/// What a table's own drops become.
pub(crate) fn modified<R: LootRandom>(table: &str, mut drops: Vec<ItemStack>, context: &mut LootContext<'_, R>) -> Vec<ItemStack> {
    let data = current();
    context.tables.push(if table.is_empty() { UNKNOWN_TABLE.to_owned() } else { table.to_owned() });
    for modifier in &data.global_modifiers {
        if modifier.conditions.iter().all(|condition| test(condition, context)) {
            drops = apply(&modifier.kind, drops, context);
        }
    }
    context.tables.pop();
    drops
}

pub(crate) fn any() -> bool {
    !current().global_modifiers.is_empty()
}

fn tagged(stack: &ItemStack, tag: &str) -> bool {
    calcite_data::tags().get(ITEMS, tag).is_some_and(|items| items.contains(&stack.item))
}

fn origin([x, y, z]: [f64; 3]) -> [i32; 3] {
    [x.floor() as i32, y.floor() as i32, z.floor() as i32]
}

fn apply<R: LootRandom>(kind: &ModifierKind, mut drops: Vec<ItemStack>, context: &mut LootContext<'_, R>) -> Vec<ItemStack> {
    let level = context.params.level;
    let [x, y, z] = origin(context.params.origin);
    match kind {
        ModifierKind::RemoveSeeds => {
            let bare = level.loaded_biome([x, y, z]).is_some_and(|biome| calcite_data::tags().get(BIOMES, "aether:no_wheat_seeds").is_some_and(|biomes| biomes.contains(&biome)));
            if bare {
                let seeds = entry_id(ITEMS, "minecraft:wheat_seeds");
                drops.retain(|stack| Some(stack.item) != seeds);
            }
        }
        ModifierKind::EnchantedGrass(item) => {
            let enchanted = level.loaded_state([x, y - 1, z]).is_some_and(|state| state.is_in_tag("aether:enchanted_grass"));
            if enchanted && context.random.next_boolean() && drops.iter().any(|stack| stack.item == *item) {
                drops.push(ItemStack::new(*item, 1, Patch::default()));
            }
        }
        ModifierKind::DoubleDrops => {
            if let Some((weapon, kind)) = strike(context)
                && tagged_weapon(weapon)
                && !entity_tagged(kind, "aether:no_skyroot_double_drops")
            {
                let again: Vec<ItemStack> = drops.iter().filter(|stack| !tagged(stack, "aether:no_skyroot_double_drops")).cloned().collect();
                drops.extend(again);
            }
        }
        ModifierKind::PigDrops => {
            if let Some((weapon, kind)) = strike(context)
                && Some(weapon) == entry_id(ITEMS, "aether:pig_slayer")
                && entity_tagged(kind, "aether:pigs")
                && context.params.entity.is_some_and(|entity| entity.this.living)
                && level.random_int(PIG_DROPS_CHANCE) == 0
            {
                let again: Vec<ItemStack> = drops.iter().filter(|stack| tagged(stack, "aether:pig_drops")).cloned().collect();
                drops.extend(again);
            }
        }
        ModifierKind::Gloves { item, patch, material } => {
            let looter = context.params.breaker || context.params.entity.and_then(|entity| entity.target(EntityTarget::This)).is_some();
            if looter && level.has_container([x, y, z]) {
                for index in 0..drops.len() {
                    if !is_armor(&drops[index], material) || context.random.next_int_bounded(GLOVES_CHANCE) >= 1 {
                        continue;
                    }
                    if let Some(gloves) = gloves_for(&drops[index], ItemStack::new(*item, 1, patch.clone()), context.random) {
                        drops[index] = gloves;
                    }
                }
            }
        }
    }
    drops
}

/// The weapon of a living attacker's full-strength hit (`EquipmentUtil.isFullStrength`), and the kind it hit.
fn strike<R: LootRandom>(context: &LootContext<'_, R>) -> Option<(u32, u32)> {
    let entity = context.params.entity?;
    let attacker = entity.direct_attacker.as_ref()?;
    let target = entity.target(EntityTarget::This)?;
    (attacker.living && !attacker.weak_strike).then(|| (attacker.mainhand.as_ref().map_or(0, |stack| stack.item), target.kind))
}

/// `SkyrootWeapon`: only the sword is one.
fn tagged_weapon(item: u32) -> bool {
    entry_id(ITEMS, "aether:skyroot_sword") == Some(item)
}

fn entity_tagged(kind: u32, tag: &str) -> bool {
    calcite_data::tags().get(ENTITY_TYPES, tag).is_some_and(|kinds| kinds.contains(&kind))
}

/// `isArmorOfMaterial`.
fn is_armor(stack: &ItemStack, material: &str) -> bool {
    use calcite_items::EquipmentSlot::{Chest, Feet, Head, Legs};
    let worn = stack.equippable().is_some_and(|equippable| matches!(equippable.slot, Head | Chest | Legs | Feet));
    let asset = stack.component("minecraft:equippable").map(|equippable| equippable.field(ASSET_ID_FIELD));
    worn && matches!(asset, Some(Value::String(asset)) if asset == material)
}

/// The gloves in place of a piece of armor, with its enchantments where gloves take them, or else enchanted afresh;
/// `None` when the armor stays.
fn gloves_for<R: LootRandom>(armor: &ItemStack, mut gloves: ItemStack, random: &mut R) -> Option<ItemStack> {
    let enchantments = armor.enchantments();
    let mut cost = 0;
    for &(enchantment, level) in &enchantments {
        cost = cost.max(min_cost(enchantment, level));
        if is_primary_item(enchantment, &gloves) {
            gloves.enchant(enchantment, level);
        }
    }
    if !enchantments.is_empty() && gloves.enchantments().is_empty() {
        let options = calcite_data::tags().get(ENCHANTMENTS, "minecraft:on_random_loot").unwrap_or(&[]).to_vec();
        gloves = enchant_item(gloves, cost, Some(&options), random);
    }
    (enchantments.is_empty() || !gloves.enchantments().is_empty()).then_some(gloves)
}

/// `SkyrootTool.doubleDrops`: a Skyroot tool that is right for the block doubles what it drops, without Silk Touch.
pub(crate) fn double_drops<R: LootRandom>(mut stack: ItemStack, context: &LootContext<'_, R>) -> ItemStack {
    const TOOLS: [&str; 4] = ["aether:skyroot_axe", "aether:skyroot_pickaxe", "aether:skyroot_shovel", "aether:skyroot_hoe"];
    let (Some(tool), Some(state)) = (context.params.tool, context.params.state) else {
        return stack;
    };
    if !TOOLS.iter().any(|name| entry_id(ITEMS, name) == Some(tool.item)) {
        return stack;
    }
    if entry_id(ENCHANTMENTS, "minecraft:silk_touch").is_some_and(|silk_touch| tool.enchantment_level(silk_touch) != 0) {
        return stack;
    }
    let block = state.block();
    let doubles = block.property("double_drops").and_then(|property| state.value(property).map(|value| property.values()[value] == "true")).unwrap_or(false);
    if (doubles || state.is_in_tag("aether:double_drops_override")) && mines(tool, state) {
        stack.count *= 2;
    }
    stack
}

/// `Tool.isCorrectForDrops`.
fn mines(tool: &ItemStack, state: calcite_data::BlockState) -> bool {
    let Some(Value::List(rules)) = tool.component("minecraft:tool").map(|tool| tool.field(0)) else {
        return false;
    };
    let block = u32::from(state.block().id());
    let holds = |set: &Value| match set {
        Value::Named(tag) => state.is_in_tag(tag),
        Value::List(entries) => entries.iter().any(|entry| matches!(entry, Value::Reference(known) if *known == block)),
        _ => false,
    };
    rules
        .iter()
        .find_map(|rule| match rule.field(2) {
            Value::Bool(correct) if holds(rule.field(0)) => Some(*correct),
            _ => None,
        })
        .unwrap_or(false)
}

/// What a loot function does to the world besides its item; the server does it once the loot is rolled.
#[derive(Clone, Debug)]
pub enum LootEffect {
    /// `SpawnXP`.
    Experience,
    /// `SpawnTNT`.
    TntPresent,
    /// `WhirlwindSpawnEntity`: one of the kinds, as many times as the count allows.
    Entities { kinds: Box<[u32]>, count: (i32, i32) },
}

/// Reads a config flag by its path, as `ConfigSerializationUtil` writes it.
pub type ConfigFlag = fn(&str) -> Option<bool>;

static CONFIG_FLAG: std::sync::OnceLock<ConfigFlag> = std::sync::OnceLock::new();

pub fn set_config_flags(flags: ConfigFlag) {
    let _ = CONFIG_FLAG.set(flags);
}

pub(crate) fn config_flag(path: &str) -> bool {
    CONFIG_FLAG.get().and_then(|flags| flags(path)).unwrap_or(false)
}
