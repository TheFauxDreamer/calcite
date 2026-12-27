//! `config/simplebackpacks.json` (`ConfigManager`, `SimpleBackpacksConfig`): read once at startup and written back, as
//! Gson does. A file that does not read is replaced by the defaults, as in the mod. The iron frame and frame recycling
//! switches and the tooltip section are kept in the file but change nothing here.

use std::path::Path;
use std::sync::OnceLock;

use serde_json::{Map, Value};

use crate::modded::gson::{boolean, int, without_comments};

const FILE: &str = "config/simplebackpacks.json";

static CONFIG: OnceLock<Config> = OnceLock::new();

#[derive(Clone, Debug, PartialEq)]
pub struct Recipes {
    pub backpack_small: bool,
    pub backpack_medium: bool,
    pub backpack_big: bool,
    pub iron_frame_small: bool,
    pub iron_frame_medium: bool,
    pub iron_frame_big: bool,
    pub dyeing: bool,
    pub frame_recycling: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rules {
    pub allow_shulker_boxes: bool,
    pub allow_bundles: bool,
    pub allow_nested_backpacks: bool,
    pub allow_storage_items: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Weights {
    pub small: i32,
    pub medium: i32,
    pub big: i32,
    pub empty: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Loot {
    pub structure_loot: bool,
    pub desert_pyramid: Weights,
    pub jungle_temple: Weights,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Death {
    pub keep_backpack: bool,
    pub spill_contents: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tooltip {
    pub show_description: bool,
    pub show_fill: bool,
    pub show_contents: bool,
    pub contents_lines: i32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Config {
    pub recipes: Recipes,
    pub rules: Rules,
    pub loot: Loot,
    pub death: Death,
    pub tooltip: Tooltip,
}

impl Default for Recipes {
    fn default() -> Recipes {
        Recipes {
            backpack_small: true,
            backpack_medium: true,
            backpack_big: true,
            iron_frame_small: true,
            iron_frame_medium: true,
            iron_frame_big: true,
            dyeing: true,
            frame_recycling: true,
        }
    }
}

impl Default for Loot {
    fn default() -> Loot {
        Loot {
            structure_loot: true,
            desert_pyramid: Weights { small: 10, medium: 4, big: 1, empty: 110 },
            jungle_temple: Weights { small: 8, medium: 3, big: 1, empty: 120 },
        }
    }
}

impl Default for Tooltip {
    fn default() -> Tooltip {
        Tooltip { show_description: true, show_fill: true, show_contents: false, contents_lines: 5 }
    }
}

type Object = Map<String, Value>;

/// A field that is an object. Gson leaves out one that is missing or null, and refuses any other value.
fn section<'a>(object: &'a Object, key: &str) -> Result<Option<&'a Object>, String> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Object(section)) => Ok(Some(section)),
        Some(other) => Err(format!("Expected BEGIN_OBJECT but was {other} at path $.{key}")),
    }
}

fn read<T>(object: &Object, key: &str, target: &mut T, value: fn(&Value) -> Result<T, String>) -> Result<(), String> {
    if let Some(found) = object.get(key).filter(|found| !found.is_null()) {
        *target = value(found)?;
    }
    Ok(())
}

impl Weights {
    /// Gson starts a weights object at zero, so a weight it leaves out is zero, not the default.
    fn read(object: &Object) -> Result<Weights, String> {
        let mut weights = Weights::default();
        read(object, "small", &mut weights.small, int)?;
        read(object, "medium", &mut weights.medium, int)?;
        read(object, "big", &mut weights.big, int)?;
        read(object, "empty", &mut weights.empty, int)?;
        Ok(weights)
    }

    fn written(&self) -> Value {
        ordered([("small", self.small.into()), ("medium", self.medium.into()), ("big", self.big.into()), ("empty", self.empty.into())])
    }
}

fn ordered<const N: usize>(entries: [(&str, Value); N]) -> Value {
    Value::Array(entries.into_iter().flat_map(|(key, value)| [Value::String(key.to_owned()), value]).collect())
}

/// Gson's pretty printing of the nested `ordered` lists: two spaces, fields in the class's order.
fn pretty(value: &Value, indent: usize, out: &mut String) {
    let Value::Array(entries) = value else {
        out.push_str(&value.to_string());
        return;
    };
    out.push('{');
    for (index, pair) in entries.chunks(2).enumerate() {
        out.push_str(if index == 0 { "\n" } else { ",\n" });
        out.push_str(&"  ".repeat(indent + 1));
        out.push_str(&format!("{}: ", pair[0]));
        pretty(&pair[1], indent + 1, out);
    }
    out.push('\n');
    out.push_str(&"  ".repeat(indent));
    out.push('}');
}

impl Config {
    fn read(text: &str) -> Result<Config, String> {
        let text = without_comments(text);
        let mut config = Config::default();
        if text.trim().is_empty() {
            return Ok(config);
        }
        let root = match serde_json::from_str(&text).map_err(|error| error.to_string())? {
            Value::Null => return Ok(config),
            Value::Object(root) => root,
            other => return Err(format!("Expected BEGIN_OBJECT but was {other}")),
        };
        if let Some(object) = section(&root, "recipes")? {
            let recipes = &mut config.recipes;
            read(object, "backpackSmall", &mut recipes.backpack_small, boolean)?;
            read(object, "backpackMedium", &mut recipes.backpack_medium, boolean)?;
            read(object, "backpackBig", &mut recipes.backpack_big, boolean)?;
            read(object, "ironFrameSmall", &mut recipes.iron_frame_small, boolean)?;
            read(object, "ironFrameMedium", &mut recipes.iron_frame_medium, boolean)?;
            read(object, "ironFrameBig", &mut recipes.iron_frame_big, boolean)?;
            read(object, "dyeing", &mut recipes.dyeing, boolean)?;
            read(object, "frameRecycling", &mut recipes.frame_recycling, boolean)?;
        }
        if let Some(object) = section(&root, "rules")? {
            let rules = &mut config.rules;
            read(object, "allowShulkerBoxes", &mut rules.allow_shulker_boxes, boolean)?;
            read(object, "allowBundles", &mut rules.allow_bundles, boolean)?;
            read(object, "allowNestedBackpacks", &mut rules.allow_nested_backpacks, boolean)?;
            read(object, "allowStorageItems", &mut rules.allow_storage_items, boolean)?;
        }
        if let Some(object) = section(&root, "loot")? {
            let loot = &mut config.loot;
            read(object, "structureLoot", &mut loot.structure_loot, boolean)?;
            if let Some(weights) = section(object, "desertPyramid")? {
                loot.desert_pyramid = Weights::read(weights)?;
            }
            if let Some(weights) = section(object, "jungleTemple")? {
                loot.jungle_temple = Weights::read(weights)?;
            }
        }
        if let Some(object) = section(&root, "death")? {
            read(object, "keepBackpackOnDeath", &mut config.death.keep_backpack, boolean)?;
            read(object, "spillContentsOnDeath", &mut config.death.spill_contents, boolean)?;
        }
        if let Some(object) = section(&root, "tooltip")? {
            let tooltip = &mut config.tooltip;
            read(object, "showDescription", &mut tooltip.show_description, boolean)?;
            read(object, "showFill", &mut tooltip.show_fill, boolean)?;
            read(object, "showContents", &mut tooltip.show_contents, boolean)?;
            read(object, "contentsLines", &mut tooltip.contents_lines, int)?;
        }
        Ok(config)
    }

    fn written(&self) -> String {
        let Config { recipes, rules, loot, death, tooltip } = self;
        let root = ordered([
            (
                "recipes",
                ordered([
                    ("backpackSmall", recipes.backpack_small.into()),
                    ("backpackMedium", recipes.backpack_medium.into()),
                    ("backpackBig", recipes.backpack_big.into()),
                    ("ironFrameSmall", recipes.iron_frame_small.into()),
                    ("ironFrameMedium", recipes.iron_frame_medium.into()),
                    ("ironFrameBig", recipes.iron_frame_big.into()),
                    ("dyeing", recipes.dyeing.into()),
                    ("frameRecycling", recipes.frame_recycling.into()),
                ]),
            ),
            (
                "rules",
                ordered([
                    ("allowShulkerBoxes", rules.allow_shulker_boxes.into()),
                    ("allowBundles", rules.allow_bundles.into()),
                    ("allowNestedBackpacks", rules.allow_nested_backpacks.into()),
                    ("allowStorageItems", rules.allow_storage_items.into()),
                ]),
            ),
            (
                "loot",
                ordered([("structureLoot", loot.structure_loot.into()), ("desertPyramid", loot.desert_pyramid.written()), ("jungleTemple", loot.jungle_temple.written())]),
            ),
            ("death", ordered([("keepBackpackOnDeath", death.keep_backpack.into()), ("spillContentsOnDeath", death.spill_contents.into())])),
            (
                "tooltip",
                ordered([
                    ("showDescription", tooltip.show_description.into()),
                    ("showFill", tooltip.show_fill.into()),
                    ("showContents", tooltip.show_contents.into()),
                    ("contentsLines", tooltip.contents_lines.into()),
                ]),
            ),
        ]);
        let mut out = String::new();
        pretty(&root, 0, &mut out);
        out
    }
}

/// `ConfigManager.init`, under the server folder.
pub fn load(root: &Path) {
    let path = root.join(FILE);
    let config = match std::fs::read_to_string(&path) {
        Ok(text) => Config::read(&text).unwrap_or_else(|problem| {
            crate::log::error(&format!("Failed to read {}, using defaults\ncom.google.gson.JsonSyntaxException: {problem}", path.display()));
            Config::default()
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Config::default(),
        Err(error) => {
            crate::log::error(&format!("Failed to read {}, using defaults\n{error}", path.display()));
            Config::default()
        }
    };
    let written = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&path, config.written()));
    if let Err(error) = written {
        crate::log::error(&format!("Failed to write {}\n{error}", path.display()));
    }
    let _ = CONFIG.set(config);
}

/// The settings `load` read, or the defaults before it has.
pub fn config() -> &'static Config {
    CONFIG.get_or_init(Config::default)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_read_over_the_defaults() {
        let config = Config::read("{\"recipes\": {\"backpackBig\": false}, /* mine */ \"rules\": null, \"death\": {\"keepBackpackOnDeath\": \"true\"}, \"other\": 1} // end").expect("the file reads");
        assert_eq!((config.recipes.backpack_big, config.recipes.backpack_small, config.death.keep_backpack), (false, true, true));
        assert_eq!(config.rules, Rules::default());
    }

    #[test]
    fn weights_left_out_are_zero() {
        let config = Config::read(r#"{"loot": {"desertPyramid": {"small": 3}}}"#).expect("the file reads");
        assert_eq!(config.loot.desert_pyramid, Weights { small: 3, ..Weights::default() });
        assert_eq!(config.loot.jungle_temple, Loot::default().jungle_temple);
    }

    #[test]
    fn wrong_types_are_refused_and_empty_files_are_the_defaults() {
        assert!(Config::read(r#"{"loot": 5}"#).is_err());
        assert!(Config::read(r#"{"tooltip": {"contentsLines": 1.5}}"#).is_err());
        assert!(Config::read("{").is_err());
        assert_eq!(Config::read(" \n"), Ok(Config::default()));
    }

    #[test]
    fn the_file_is_written_as_gson_writes_it() {
        let written = Config::default().written();
        assert!(written.starts_with("{\n  \"recipes\": {\n    \"backpackSmall\": true,\n"));
        assert!(written.contains("\n    \"desertPyramid\": {\n      \"small\": 10,\n"));
        assert!(written.ends_with("    \"contentsLines\": 5\n  }\n}"));
        assert_eq!(Config::read(&written), Ok(Config::default()));
    }
}
