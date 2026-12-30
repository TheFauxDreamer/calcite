use calcite_data::ItemNameRule;
use calcite_items::{ItemStack, Value};
use calcite_nbt::Tag;

use super::text::Text;

const RARITY_COLORS: [&str; 5] = ["white", "yellow", "aqua", "light_purple", "green"];
const SQUARE_BRACKETS: &str = "chat.square_brackets";
const SHOW_ITEM: &str = "show_item";
const LODESTONE_COMPASS_NAME: &str = "item.minecraft.lodestone_compass";
const LODESTONE_TRACKER: &str = "minecraft:lodestone_tracker";
const PROFILE: &str = "minecraft:profile";
const BASE_COLOR: &str = "minecraft:base_color";
const BLOCK_STATE: &str = "minecraft:block_state";
const KIND: &str = "kind";
const PROFILE_NAME_FIELDS: [usize; 2] = [1, 0];

pub fn hover_name(stack: &ItemStack) -> Tag {
    if let Some(name) = stack.custom_name() {
        return name.clone();
    }
    if let Some(title) = stack.book_title() {
        return Tag::String(title.to_owned());
    }
    item_name(stack)
}

pub fn item_name(stack: &ItemStack) -> Tag {
    let plain = || stack.item_name().cloned().unwrap_or_else(|| Tag::String(String::new()));
    match calcite_data::item_interaction(stack.item).name {
        ItemNameRule::Default => plain(),
        ItemNameRule::Air => stack.default_item_name().cloned().unwrap_or_else(|| Tag::String(String::new())),
        ItemNameRule::Compass if stack.component(LODESTONE_TRACKER).is_some() => Text::translatable(LODESTONE_COMPASS_NAME, Vec::new()).into_tag(),
        ItemNameRule::Compass => plain(),
        ItemNameRule::Marker(description) => {
            let kind = stack.component(BLOCK_STATE).and_then(marker_kind).unwrap_or_else(|| default_marker_kind(stack.item));
            Text::translatable(&format!("{description}.{kind}"), Vec::new()).into_tag()
        }
        ItemNameRule::PlayerHead(description) => match stack.component(PROFILE).and_then(profile_name) {
            Some(name) => Text::translatable(&format!("{description}.named"), vec![Tag::String(name.to_owned())]).into_tag(),
            None => plain(),
        },
        ItemNameRule::Potion(description) => match stack.potion_contents() {
            Some(potion) => {
                let suffix = potion.custom_name.or_else(|| potion.potion.map(calcite_data::potion_name)).unwrap_or("empty");
                Text::translatable(&format!("{description}.effect.{suffix}"), Vec::new()).into_tag()
            }
            None => plain(),
        },
        ItemNameRule::Shield(description) => match stack.component(BASE_COLOR) {
            Some(Value::Enum(color)) => {
                let color = calcite_data::dye_name(usize::from(*color)).expect("a base color is a dye");
                Text::translatable(&format!("{description}.{color}"), Vec::new()).into_tag()
            }
            _ => plain(),
        },
    }
}

/// The kind a marker's block state component sets.
fn marker_kind(states: &Value) -> Option<&str> {
    let Value::Map(states) = states else {
        return None;
    };
    states.iter().find_map(|(name, value)| match (name, value) {
        (Value::String(name), Value::String(value)) if name == KIND => Some(value.as_str()),
        _ => None,
    })
}

fn default_marker_kind(item: u32) -> &'static str {
    let block = u16::try_from(calcite_data::item_interaction(item).block).ok().and_then(calcite_data::Block::from_id);
    block.and_then(|block| crate::world::interaction::value(block.default_state(), KIND)).unwrap_or_default()
}

fn profile_name(profile: &Value) -> Option<&str> {
    let Value::Choice(side, fields) = profile.field(0) else {
        unreachable!("a profile is a full or partial one");
    };
    match fields.field(PROFILE_NAME_FIELDS[usize::from(*side)]) {
        Value::String(name) => Some(name),
        _ => None,
    }
}

pub fn display_name(stack: &ItemStack) -> Tag {
    let mut name = Text::empty().append(hover_name(stack));
    if stack.has_custom_name() {
        name = name.italic();
    }
    let bracketed = Text::translatable(SQUARE_BRACKETS, vec![name.into_tag()]);
    if stack.is_empty() {
        return bracketed.into_tag();
    }
    let Tag::Compound(mut event) = stack.encode_template() else {
        unreachable!("an item template encodes as a compound");
    };
    event.insert("action".to_owned(), Tag::String(SHOW_ITEM.to_owned()));
    bracketed
        .color(RARITY_COLORS[usize::from(stack.rarity())])
        .hover_event(Tag::Compound(event.into_java_order()))
        .into_tag()
}
