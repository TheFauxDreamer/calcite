//! Recipes on blocks in the world: Nitrogen's `BlockStateRecipeSerializer`, and The Aether's
//! `BiomeParameterRecipeSerializer` and `PlacementBanRecipeSerializer`; and how Fabric sends them to clients
//! (`ClientboundRecipeSyncPayload`).

use calcite_codec::json::{self, Members};
use calcite_codec::{DataResult, Either, Fields, either};
use calcite_data::block_recipes::{Banned, BiomeKey, BlockConversion, BlockPair, ConversionKind, PlacementBan};
use calcite_data::{Block, RecipeData, identifier};
use calcite_java::json::JsonElement;
use calcite_loot::decode::holders::{by_name, identifier as read_identifier, tag_key};
use calcite_nbt::{Compound, Tag, write_any};
use calcite_protocol::{write_utf, write_varint};

use crate::display::holder_set;
use crate::library;
use crate::parts::{Source, ingredient_field};
use crate::recipe::{Decoded, Station};

const BLOCKS: &str = "minecraft:block";
const MAX_STRING: usize = 32767;

fn pair_members(members: &Members) -> DataResult<'_, BlockPair> {
    let mut fields = Fields::new();
    let block = fields.take(json::field(members, "block", |block| by_name(BLOCKS, block)));
    let properties = fields.take(json::optional_field(members, "properties", |map| json::unbounded_map(map, |value| json::string(value).map(str::to_owned))));
    fields.finish(|| {
        let block = Block::from_id(block? as u16)?;
        let known = |(name, value): (String, String)| {
            let property = block.property(&name)?;
            property.values().contains(&value.as_str()).then(|| (name.into_boxed_str(), value.into_boxed_str()))
        };
        Some(BlockPair { block, properties: properties?.map(|entries| entries.into_iter().filter_map(known).collect()) })
    })
}

fn pair(input: &JsonElement) -> DataResult<'_, BlockPair> {
    json::map(input).flat_map(pair_members)
}

fn tagged(members: &Members) -> DataResult<'_, Vec<BlockPair>> {
    json::field(members, "tag", read_identifier).map(|tag| {
        let tags = calcite_data::tags();
        let blocks = tags.get(BLOCKS, &tag).unwrap_or(&[]);
        blocks.iter().filter_map(|&block| Some(BlockPair { block: Block::from_id(block as u16)?, properties: None })).collect()
    })
}

/// `BlockStateIngredient.Value`: a block or a tag, not both.
fn value(input: &JsonElement) -> DataResult<'_, Vec<BlockPair>> {
    json::map(input).flat_map(|members| match (pair_members(members), tagged(members)) {
        (DataResult::Success(_), DataResult::Success(_)) => DataResult::fixed("Both alternatives read successfully, cannot pick the correct one"),
        (DataResult::Success(pair), _) => DataResult::Success(vec![pair]),
        (_, DataResult::Success(pairs)) => DataResult::Success(pairs),
        (block, tag) => {
            let mut fields = Fields::new();
            let block = fields.take(block);
            let tag = fields.take(tag);
            fields.finish(|| block.map(|pair| vec![pair]).or(tag))
        }
    })
}

/// `BlockStateIngredient`, dissolved: every block and state it takes.
fn ingredient(input: &JsonElement) -> DataResult<'_, Vec<BlockPair>> {
    either(json::list(input, value), || value(input)).map(|found| {
        let pairs = match found {
            Either::Left(lists) => lists.into_iter().flatten().collect(),
            Either::Right(pairs) => pairs,
        };
        let mut distinct: Vec<BlockPair> = Vec::with_capacity(pairs.len());
        for pair in pairs {
            if !distinct.contains(&pair) {
                distinct.push(pair);
            }
        }
        distinct
    })
}

fn biome(input: &JsonElement) -> DataResult<'_, BiomeKey> {
    match input {
        JsonElement::String(text) if text.starts_with('#') => tag_key(input).map(|tag| BiomeKey::Tag(tag.into())),
        _ => json::string(input).flat_map(|text| match identifier::read(text) {
            Ok(id) => DataResult::Success(BiomeKey::Biome(id.into())),
            Err(message) => DataResult::error(move || format!("Not a valid resource location: {text} {message}")),
        }),
    }
}

/// These recipes have no book category, no display and no placement.
fn hidden(station: Station) -> Decoded {
    Decoded::special(station)
}

pub fn conversion<'a>(kind: &str, members: &'a Members) -> DataResult<'a, Decoded> {
    let kind = match kind {
        "aether:ambrosium_enchanting" => ConversionKind::Ambrosium,
        "aether:swet_ball_conversion" => ConversionKind::SwetBall,
        "aether:icestone_freezable" => ConversionKind::Icestone,
        "aether:accessory_freezable" => ConversionKind::Accessory,
        _ => ConversionKind::Placement,
    };
    let mut fields = Fields::new();
    let biome = match kind {
        ConversionKind::SwetBall | ConversionKind::Placement => fields.take(json::optional_field(members, "biome", biome)),
        _ => Some(None),
    };
    let ingredient = fields.take(json::field(members, "ingredient", ingredient));
    let result = fields.take(json::field(members, "result", pair));
    let function = fields.take(json::optional_field(members, "mcfunction", read_identifier));
    fields.finish(|| {
        let conversion = BlockConversion { recipe: 0, kind, ingredient: ingredient?, result: result?, biome: biome?, function: function?.map(String::into_boxed_str) };
        Some(hidden(Station::Conversion(conversion)))
    })
}

pub fn ban<'a>(kind: &str, members: &'a Members) -> DataResult<'a, Decoded> {
    let mut fields = Fields::new();
    let biome = fields.take(json::field(members, "biome", biome));
    let bypass = fields.take(json::optional_field(members, "bypass", ingredient));
    let banned = if kind == "aether:item_placement_ban" {
        ingredient_field(&mut fields, members, "ingredient").map(|source| Banned::Items { tag: source.tag, items: source.items })
    } else {
        fields.take(json::field(members, "ingredient", ingredient)).map(Banned::Blocks)
    };
    fields.finish(|| Some(hidden(Station::Ban(PlacementBan { recipe: 0, biome: biome?, bypass: bypass?, banned: banned? }))))
}

/// `BlockStateRecipeUtil.writePair`.
fn write_pair(out: &mut Vec<u8>, pair: &BlockPair) {
    if pair.block.default_state().is_air() && pair.properties.is_none() {
        out.push(0);
        return;
    }
    out.push(1);
    write_utf(out, pair.block.name(), MAX_STRING).expect("block names fit a string");
    match &pair.properties {
        None => out.push(0),
        Some(properties) => {
            out.push(1);
            let mut tag = Compound::new();
            for (name, value) in properties {
                tag.insert(name.to_string(), Tag::String(value.to_string()));
            }
            write_any(Some(&Tag::Compound(tag)), out);
        }
    }
}

fn write_ingredient(out: &mut Vec<u8>, pairs: &[BlockPair]) {
    write_varint(out, pairs.len() as i32);
    for pair in pairs {
        write_pair(out, pair);
    }
}

/// `ByteBufCodecs.fromCodecWithRegistries`: the codec's NBT.
fn write_biome(out: &mut Vec<u8>, biome: &BiomeKey) {
    write_any(Some(&Tag::String(biome.text())), out);
}

const SYNCED: [(&str, Option<ConversionKind>); 7] = [
    ("aether:ambrosium_enchanting", Some(ConversionKind::Ambrosium)),
    ("aether:swet_ball_conversion", Some(ConversionKind::SwetBall)),
    ("aether:icestone_freezable", Some(ConversionKind::Icestone)),
    ("aether:accessory_freezable", Some(ConversionKind::Accessory)),
    ("aether:placement_conversion", Some(ConversionKind::Placement)),
    ("aether:item_placement_ban", None),
    ("aether:block_placement_ban", None),
];

/// The body of `fabric:recipe_sync`: the recipes of each serializer a mod marked with
/// `RecipeSynchronization.synchronizeRecipeSerializer` and the client knows, or `None` when there are none.
pub fn synced(data: &RecipeData, supported: &[String]) -> Option<Vec<u8>> {
    let name = |out: &mut Vec<u8>, name: &str| write_utf(out, name, MAX_STRING).expect("recipe names fit a string");
    let mut entries = Vec::new();
    for (serializer, conversion) in SYNCED.into_iter().filter(|(serializer, _)| supported.iter().any(|known| known == serializer)) {
        let mut recipes: Vec<Vec<u8>> = Vec::new();
        match conversion {
            Some(kind) => {
                for recipe in data.mods.conversions.iter().filter(|recipe| recipe.kind == kind) {
                    let mut out = Vec::new();
                    name(&mut out, &data.recipe(recipe.recipe).name);
                    if matches!(kind, ConversionKind::SwetBall | ConversionKind::Placement) {
                        out.push(u8::from(recipe.biome.is_some()));
                        if let Some(biome) = &recipe.biome {
                            write_biome(&mut out, biome);
                        }
                    }
                    write_ingredient(&mut out, &recipe.ingredient);
                    write_pair(&mut out, &recipe.result);
                    out.push(u8::from(recipe.function.is_some()));
                    if let Some(function) = &recipe.function {
                        name(&mut out, function);
                    }
                    recipes.push(out);
                }
            }
            None => {
                let items = serializer == "aether:item_placement_ban";
                for ban in data.mods.bans.iter().filter(|ban| matches!(ban.banned, Banned::Items { .. }) == items) {
                    let mut out = Vec::new();
                    name(&mut out, &data.recipe(ban.recipe).name);
                    write_biome(&mut out, &ban.biome);
                    out.push(u8::from(ban.bypass.is_some()));
                    if let Some(bypass) = &ban.bypass {
                        write_ingredient(&mut out, bypass);
                    }
                    match &ban.banned {
                        Banned::Items { tag, items } => holder_set(&mut out, &Source { tag: tag.clone(), items: items.clone() }),
                        Banned::Blocks(blocks) => write_ingredient(&mut out, blocks),
                    }
                    recipes.push(out);
                }
            }
        }
        if !recipes.is_empty() {
            entries.push((serializer, recipes));
        }
    }
    for serializer in [library::ALLOYING, library::ANVIL, library::INFUSION] {
        if supported.iter().any(|known| known == serializer)
            && let Some(recipes) = library::synced(data, serializer).filter(|recipes| !recipes.is_empty())
        {
            entries.push((serializer, recipes));
        }
    }
    if entries.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    write_varint(&mut out, entries.len() as i32);
    for (serializer, recipes) in entries {
        name(&mut out, serializer);
        write_varint(&mut out, recipes.len() as i32);
        for recipe in recipes {
            out.extend_from_slice(&recipe);
        }
    }
    Some(out)
}
