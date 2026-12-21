//! The minimap's two large option values. The server never looks inside them: it keeps what an editor sends, writes it
//! to its own file beside the profile and sends it on. What matters is that every encoding round-trips as the
//! original's does, quirks included.

use std::collections::HashMap;

use calcite_java::json::{JsonElement, parse_lenient};
use calcite_mod_api::nbt::{Compound, Tag};

use crate::java;

/// A setting a radar category overrides.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Setting {
    Bool(bool),
    Double(f64),
    Int(i32),
}

/// `EntityRadarCategoryData`: a category of entities on the radar, with its sub-categories.
///
/// Built from NBT it goes through its builder, which sorts the include and exclude lists and keeps the settings in a
/// `HashMap`. Read from JSON, Gson fills its fields directly: the lists stay as written, the settings keep the file's
/// order (a `LinkedTreeMap`), and every number becomes a double.
#[derive(Debug, Clone, PartialEq)]
pub struct RadarCategory {
    pub hard_include: Option<String>,
    pub include_list: Option<Vec<String>>,
    pub include_in_super: bool,
    pub exclude_mode: Option<ExcludeMode>,
    pub exclude_list: Option<Vec<String>>,
    pub name: Option<String>,
    pub protection: bool,
    /// In the order the map iterates them.
    pub settings: Option<Vec<(String, Setting)>>,
    pub sub_categories: Option<Vec<RadarCategory>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExcludeMode {
    Only,
    AllBut,
}

impl ExcludeMode {
    fn name(self) -> &'static str {
        match self {
            ExcludeMode::Only => "ONLY",
            ExcludeMode::AllBut => "ALL_BUT",
        }
    }

    /// `ExcludeListMode.valueOf`.
    fn from_name(name: &str) -> Option<ExcludeMode> {
        match name {
            "ONLY" => Some(ExcludeMode::Only),
            "ALL_BUT" => Some(ExcludeMode::AllBut),
            _ => None,
        }
    }
}

impl RadarCategory {
    /// `EntityRadarCategoryConstants.NULL_DATA`, the option's default: a builder's defaults with the name `null`.
    pub fn null_data() -> RadarCategory {
        RadarCategory {
            hard_include: Some("nothing".to_owned()),
            include_list: Some(Vec::new()),
            include_in_super: false,
            exclude_mode: Some(ExcludeMode::Only),
            exclude_list: Some(Vec::new()),
            name: Some("null".to_owned()),
            protection: false,
            settings: Some(Vec::new()),
            sub_categories: Some(Vec::new()),
        }
    }

    /// `FilterObjectCategoryDataNbtSerializer.serialize`.
    pub fn to_compound(&self) -> Compound {
        let mut compound = Compound::new();
        compound.insert("n".to_owned(), Tag::String(self.name.clone().unwrap_or_default()));
        compound.insert("p".to_owned(), Tag::Byte(i8::from(self.protection)));
        let settings: Compound = self
            .settings
            .iter()
            .flatten()
            .map(|(key, setting)| {
                let tag = match setting {
                    Setting::Bool(value) => Tag::Byte(i8::from(*value)),
                    Setting::Double(value) => Tag::Double(*value),
                    Setting::Int(value) => Tag::Int(*value),
                };
                (key.clone(), tag)
            })
            .collect();
        compound.insert("v".to_owned(), Tag::Compound(settings));
        let subs = self.sub_categories.iter().flatten().map(|sub| Tag::Compound(sub.to_compound())).collect();
        compound.insert("s".to_owned(), Tag::List(subs));
        compound.insert("h".to_owned(), Tag::String(self.hard_include.clone().unwrap_or_default()));
        compound.insert("i".to_owned(), Tag::Byte(i8::from(self.include_in_super)));
        compound.insert("m".to_owned(), Tag::String(self.exclude_mode.unwrap_or(ExcludeMode::Only).name().to_owned()));
        let strings = |list: &Option<Vec<String>>| Tag::List(list.iter().flatten().map(|entry| Tag::String(entry.clone())).collect());
        compound.insert("l".to_owned(), strings(&self.include_list));
        compound.insert("e".to_owned(), strings(&self.exclude_list));
        compound
    }

    /// `FilterObjectCategoryDataNbtSerializer.deserialize`, through the builder: `None` where it throws.
    pub fn from_compound(compound: &Compound) -> Option<RadarCategory> {
        let mut settings = Vec::new();
        if let Some(Tag::Compound(overrides)) = compound.get("v") {
            for (key, tag) in overrides.iter_java_order() {
                let setting = match tag {
                    Tag::Byte(value) => Setting::Bool(*value == 1),
                    Tag::Double(value) => Setting::Double(*value),
                    Tag::Int(value) => Setting::Int(*value),
                    _ => return None,
                };
                settings.push((key.to_owned(), setting));
            }
        }
        let mut sub_categories = Vec::new();
        for tag in list_or_empty(compound, "s") {
            let Tag::Compound(sub) = tag else {
                return None;
            };
            sub_categories.push(RadarCategory::from_compound(sub)?);
        }
        let exclude_mode = ExcludeMode::from_name(&string_or(compound, "m", ""))?;
        let mut include_list = strings(list_or_empty(compound, "l"))?;
        let mut exclude_list = strings(list_or_empty(compound, "e"))?;
        include_list.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        exclude_list.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        let keys: Vec<&str> = settings.iter().map(|(key, _)| key.as_str()).collect();
        let order = java::string_map_order(&keys);
        let settings = order.iter().map(|key| settings.iter().find(|(known, _)| known == key).cloned().expect("ordered from these keys")).collect();
        Some(RadarCategory {
            hard_include: Some(string_or(compound, "h", "")),
            include_list: Some(include_list),
            include_in_super: boolean_or(compound, "i", false),
            exclude_mode: Some(exclude_mode),
            exclude_list: Some(exclude_list),
            name: Some(string_or(compound, "n", "")),
            protection: boolean_or(compound, "p", false),
            settings: Some(settings),
            sub_categories: Some(sub_categories),
        })
    }

    /// `Gson.toJson` with pretty printing, as the category is saved to its file. Fields go in Gson's order: the class's
    /// own, then its superclass's; a missing one is left out.
    pub fn to_json(&self) -> String {
        let mut out = String::new();
        self.write_json(&mut out, 0);
        out
    }

    fn write_json(&self, out: &mut String, depth: usize) {
        let mut fields: Vec<(&str, Box<dyn Fn(&mut String, usize) + '_>)> = Vec::new();
        if let Some(text) = &self.hard_include {
            fields.push(("hardInclude", Box::new(move |out: &mut String, _| push_string(out, text))));
        }
        if let Some(list) = &self.include_list {
            fields.push(("includeList", Box::new(move |out: &mut String, depth| write_strings(out, list, depth))));
        }
        fields.push(("includeListInSuperCategory", Box::new(|out: &mut String, _| out.push_str(bool_text(self.include_in_super)))));
        if let Some(mode) = self.exclude_mode {
            fields.push(("excludeMode", Box::new(move |out: &mut String, _| push_string(out, mode.name()))));
        }
        if let Some(list) = &self.exclude_list {
            fields.push(("excludeList", Box::new(move |out: &mut String, depth| write_strings(out, list, depth))));
        }
        if let Some(text) = &self.name {
            fields.push(("name", Box::new(move |out: &mut String, _| push_string(out, text))));
        }
        fields.push(("protection", Box::new(|out: &mut String, _| out.push_str(bool_text(self.protection)))));
        if let Some(settings) = &self.settings {
            fields.push((
                "settingOverrides",
                Box::new(move |out: &mut String, depth| {
                    write_container(out, depth, '{', '}', settings.len(), |out, index, depth| {
                        let (key, setting) = &settings[index];
                        push_string(out, key);
                        out.push_str(": ");
                        match setting {
                            Setting::Bool(value) => out.push_str(bool_text(*value)),
                            Setting::Double(value) => out.push_str(&java::double_text(*value)),
                            Setting::Int(value) => out.push_str(&value.to_string()),
                        }
                        let _ = depth;
                    });
                }),
            ));
        }
        if let Some(subs) = &self.sub_categories {
            fields.push((
                "subCategories",
                Box::new(move |out: &mut String, depth| {
                    write_container(out, depth, '[', ']', subs.len(), |out, index, depth| subs[index].write_json(out, depth));
                }),
            ));
        }
        write_container(out, depth, '{', '}', fields.len(), |out, index, depth| {
            let (name, write) = &fields[index];
            push_string(out, name);
            out.push_str(": ");
            write(out, depth);
        });
    }

    /// `Gson.fromJson` into the class, leniently, as the file is read.
    pub fn from_json(text: &str) -> Result<RadarCategory, String> {
        let element = parse_lenient(text).map_err(|error| error.syntax_exception())?;
        RadarCategory::from_element(&element)
    }

    fn from_element(element: &JsonElement) -> Result<RadarCategory, String> {
        let JsonElement::Object(members) = element else {
            return Err(format!("Expected BEGIN_OBJECT but was {}", calcite_java::json::gson_type(element)));
        };
        let mut category = RadarCategory {
            hard_include: None,
            include_list: None,
            include_in_super: false,
            exclude_mode: None,
            exclude_list: None,
            name: None,
            protection: false,
            settings: None,
            sub_categories: None,
        };
        for (name, value) in members {
            match name.as_str() {
                "hardInclude" => category.hard_include = json_string(value)?,
                "includeList" => category.include_list = json_strings(value)?,
                "includeListInSuperCategory" => {
                    if let Some(value) = json_bool(value)? {
                        category.include_in_super = value;
                    }
                }
                "excludeMode" => category.exclude_mode = json_string(value)?.and_then(|name| ExcludeMode::from_name(&name)),
                "excludeList" => category.exclude_list = json_strings(value)?,
                "name" => category.name = json_string(value)?,
                "protection" => {
                    if let Some(value) = json_bool(value)? {
                        category.protection = value;
                    }
                }
                "settingOverrides" => category.settings = json_settings(value)?,
                "subCategories" => {
                    category.sub_categories = match value {
                        JsonElement::Null => None,
                        JsonElement::Array(elements) => Some(elements.iter().map(RadarCategory::from_element).collect::<Result<_, _>>()?),
                        other => return Err(format!("Expected BEGIN_ARRAY but was {}", calcite_java::json::gson_type(other))),
                    }
                }
                _ => {}
            }
        }
        Ok(category)
    }
}

/// `CompoundTag.getStringOr`.
fn string_or(compound: &Compound, key: &str, fallback: &str) -> String {
    match compound.get(key) {
        Some(Tag::String(text)) => text.clone(),
        _ => fallback.to_owned(),
    }
}

/// `CompoundTag.getBooleanOr`: any number is a boolean, true unless its low byte is zero.
fn boolean_or(compound: &Compound, key: &str, fallback: bool) -> bool {
    match compound.get(key) {
        Some(Tag::Byte(value)) => *value != 0,
        Some(Tag::Short(value)) => *value as i8 != 0,
        Some(Tag::Int(value)) => *value as i8 != 0,
        Some(Tag::Long(value)) => *value as i8 != 0,
        Some(Tag::Float(value)) => (value.floor() as i32 & 0xff) != 0,
        Some(Tag::Double(value)) => (value.floor() as i32 & 0xff) != 0,
        _ => fallback,
    }
}

/// `CompoundTag.getIntOr`: any number, as an int.
fn int_or(compound: &Compound, key: &str, fallback: i32) -> i32 {
    match compound.get(key) {
        Some(Tag::Byte(value)) => i32::from(*value),
        Some(Tag::Short(value)) => i32::from(*value),
        Some(Tag::Int(value)) => *value,
        Some(Tag::Long(value)) => *value as i32,
        Some(Tag::Float(value)) => value.floor() as i32,
        Some(Tag::Double(value)) => value.floor() as i32,
        _ => fallback,
    }
}

fn list_or_empty<'c>(compound: &'c Compound, key: &str) -> &'c [Tag] {
    match compound.get(key) {
        Some(Tag::List(list)) => list,
        _ => &[],
    }
}

/// Each tag's `asString().get()`, which throws for anything but a string.
fn strings(tags: &[Tag]) -> Option<Vec<String>> {
    tags.iter()
        .map(|tag| match tag {
            Tag::String(text) => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn bool_text(value: bool) -> &'static str {
    if value { "true" } else { "false" }
}

/// A string as Gson writes it, escaping HTML characters as it does by default.
fn push_string(out: &mut String, text: &str) {
    calcite_java::gson::push_string(out, text, true);
}

fn write_strings(out: &mut String, list: &[String], depth: usize) {
    write_container(out, depth, '[', ']', list.len(), |out, index, _| push_string(out, &list[index]));
}

/// An array or object the way Gson's pretty printer lays it out: two spaces a level, and empty ones closed right away.
fn write_container(out: &mut String, depth: usize, open: char, close: char, count: usize, mut each: impl FnMut(&mut String, usize, usize)) {
    out.push(open);
    if count == 0 {
        out.push(close);
        return;
    }
    for index in 0..count {
        if index > 0 {
            out.push(',');
        }
        out.push('\n');
        out.push_str(&"  ".repeat(depth + 1));
        each(out, index, depth + 1);
    }
    out.push('\n');
    out.push_str(&"  ".repeat(depth));
    out.push(close);
}

/// Gson's `String` adapter: numbers and booleans read as their text.
fn json_string(element: &JsonElement) -> Result<Option<String>, String> {
    match element {
        JsonElement::Null => Ok(None),
        JsonElement::String(text) | JsonElement::Number(text) => Ok(Some(text.clone())),
        JsonElement::Bool(value) => Ok(Some(bool_text(*value).to_owned())),
        other => Err(format!("Expected a string but was {}", calcite_java::json::gson_type(other))),
    }
}

/// Gson's `Boolean` adapter: a string reads as `Boolean.parseBoolean`; a null leaves a primitive field alone.
fn json_bool(element: &JsonElement) -> Result<Option<bool>, String> {
    match element {
        JsonElement::Null => Ok(None),
        JsonElement::Bool(value) => Ok(Some(*value)),
        JsonElement::String(text) => Ok(Some(text.eq_ignore_ascii_case("true"))),
        other => Err(format!("Expected a boolean but was {}", calcite_java::json::gson_type(other))),
    }
}

fn json_strings(element: &JsonElement) -> Result<Option<Vec<String>>, String> {
    match element {
        JsonElement::Null => Ok(None),
        JsonElement::Array(elements) => elements.iter().map(|element| json_string(element).map(Option::unwrap_or_default)).collect::<Result<_, _>>().map(Some),
        other => Err(format!("Expected BEGIN_ARRAY but was {}", calcite_java::json::gson_type(other))),
    }
}

/// A `Map<String, Object>`: Gson's object adapter reads every number as a double. Nulls are kept out, as writing the
/// map again would leave them out.
fn json_settings(element: &JsonElement) -> Result<Option<Vec<(String, Setting)>>, String> {
    match element {
        JsonElement::Null => Ok(None),
        JsonElement::Object(members) => {
            let mut settings = Vec::new();
            for (key, value) in members {
                let setting = match value {
                    JsonElement::Null => continue,
                    JsonElement::Bool(value) => Setting::Bool(*value),
                    JsonElement::Number(text) => Setting::Double(java::parse_double(text)?),
                    other => return Err(format!("Unsupported category setting type: {}", calcite_java::json::gson_type(other))),
                };
                settings.retain(|(known, _): &(String, Setting)| known != key);
                settings.push((key.clone(), setting));
            }
            Ok(Some(settings))
        }
        other => Err(format!("Expected BEGIN_OBJECT but was {}", calcite_java::json::gson_type(other))),
    }
}

/// One info display's settings (`InfoDisplayConfigData`).
#[derive(Debug, Clone, PartialEq)]
pub struct InfoDisplay {
    pub background_color: Option<i32>,
    pub text_color: Option<i32>,
    pub state: Option<String>,
}

/// `InfoDisplayManagerConfigData`: the info displays in order, with their settings.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct InfoDisplays {
    pub order: Vec<String>,
    pub configs: HashMap<String, InfoDisplay>,
}

/// The line prefixes `InfoDisplayIO` writes.
const ORDER_LINE: &str = "infoDisplayOrder";
const DISPLAY_LINE: &str = "infoDisplay";
const UNSET: &str = "-";

impl InfoDisplays {
    /// `MinimapValueSyncCodecs.INFO_DISPLAY_CONFIG`'s encoder.
    pub fn to_compound(&self) -> Compound {
        let mut compound = Compound::new();
        compound.insert("o".to_owned(), Tag::List(self.order.iter().map(|id| Tag::String(id.clone())).collect()));
        let mut configs = Compound::new();
        for id in &self.order {
            let Some(display) = self.configs.get(id) else {
                continue;
            };
            let mut tag = Compound::new();
            if let Some(state) = &display.state {
                tag.insert("s".to_owned(), Tag::String(state.clone()));
            }
            if let Some(color) = display.background_color {
                tag.insert("b".to_owned(), Tag::Int(color));
            }
            if let Some(color) = display.text_color {
                tag.insert("t".to_owned(), Tag::Int(color));
            }
            if !tag.is_empty() {
                configs.insert(id.clone(), Tag::Compound(tag));
            }
        }
        compound.insert("c".to_owned(), Tag::Compound(configs));
        compound
    }

    /// Its decoder.
    pub fn from_compound(compound: &Compound) -> InfoDisplays {
        let order: Vec<String> = list_or_empty(compound, "o")
            .iter()
            .map(|tag| match tag {
                Tag::String(text) => text.clone(),
                _ => String::new(),
            })
            .collect();
        let empty = Compound::new();
        let configs_tag = match compound.get("c") {
            Some(Tag::Compound(configs)) => configs,
            _ => &empty,
        };
        let mut configs = HashMap::new();
        for id in &order {
            let display = match configs_tag.get(id) {
                Some(Tag::Compound(tag)) if !tag.is_empty() => InfoDisplay {
                    state: tag.contains_key("s").then(|| string_or(tag, "s", "")),
                    background_color: tag.contains_key("b").then(|| int_or(tag, "b", 0)),
                    text_color: tag.contains_key("t").then(|| int_or(tag, "t", 0)),
                },
                _ => InfoDisplay { background_color: None, text_color: None, state: None },
            };
            configs.insert(id.clone(), display);
        }
        InfoDisplays { order, configs }
    }

    /// `InfoDisplayIO.encode`. The original warns about a display in the order without settings; every one decoded
    /// here has settings.
    pub fn encode(&self) -> String {
        let mut out = String::from(ORDER_LINE);
        for id in &self.order {
            out.push(':');
            out.push_str(id);
        }
        out.push('\n');
        for id in &self.order {
            let Some(display) = self.configs.get(id) else {
                continue;
            };
            let state = display.state.as_deref().unwrap_or(UNSET);
            let text = display.text_color.map_or_else(|| UNSET.to_owned(), |color| color.to_string());
            let background = display.background_color.map_or_else(|| UNSET.to_owned(), |color| color.to_string());
            out.push_str(&format!("{DISPLAY_LINE}:{id}:{state}:{text}:{background}\n"));
        }
        out
    }

    /// `InfoDisplayIO.decode`, or the message of what it throws on a short line or a bad number.
    pub fn decode(text: &str) -> Result<InfoDisplays, String> {
        let mut displays = InfoDisplays::default();
        for line in text.lines() {
            let args = java::split(line, ':');
            let arg = |index: usize| args.get(index).copied().ok_or_else(|| format!("Index {index} out of bounds for length {}", args.len()));
            if args[0] == ORDER_LINE {
                for id in args.iter().skip(1) {
                    if !displays.order.iter().any(|known| known == id) {
                        displays.order.push((*id).to_owned());
                    }
                }
            } else if args[0] == DISPLAY_LINE {
                let id = arg(1)?;
                let state = arg(2)?;
                let text_color = arg(3)?;
                let background = arg(4)?;
                let number = |text: &str| if text == UNSET { Ok(None) } else { java::parse_int(text).map(Some) };
                let display = InfoDisplay {
                    state: (state != UNSET).then(|| state.to_owned()),
                    text_color: number(text_color)?,
                    background_color: number(background)?,
                };
                displays.configs.insert(id.to_owned(), display);
            }
        }
        Ok(displays)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_category_is_written_as_gson_writes_it() {
        let json = RadarCategory::null_data().to_json();
        assert_eq!(
            json,
            "{\n  \"hardInclude\": \"nothing\",\n  \"includeList\": [],\n  \"includeListInSuperCategory\": false,\n  \"excludeMode\": \"ONLY\",\n  \"excludeList\": [],\n  \"name\": \"null\",\n  \"protection\": false,\n  \"settingOverrides\": {},\n  \"subCategories\": []\n}"
        );
        assert_eq!(RadarCategory::from_json(&json), Ok(RadarCategory::null_data()));
    }

    #[test]
    fn categories_from_nbt_are_sorted_and_numbers_from_json_are_doubles() {
        let mut compound = RadarCategory::null_data().to_compound();
        compound.insert("l".to_owned(), Tag::List(vec![Tag::String("b".into()), Tag::String("a".into())]));
        compound.insert("v".to_owned(), Tag::Compound([("x".to_owned(), Tag::Int(3))].into_iter().collect()));
        let category = RadarCategory::from_compound(&compound).unwrap();
        assert_eq!(category.include_list, Some(vec!["a".to_owned(), "b".to_owned()]));
        let reread = RadarCategory::from_json(&category.to_json()).unwrap();
        assert_eq!(reread.settings, Some(vec![("x".to_owned(), Setting::Double(3.0))]));
    }

    #[test]
    fn info_displays_round_trip_through_text() {
        let text = "infoDisplayOrder:coords:biome\ninfoDisplay:coords:-:3:-\ninfoDisplay:biome:on:-:7\n";
        let displays = InfoDisplays::decode(text).unwrap();
        assert_eq!(displays.encode(), text);
        assert_eq!(InfoDisplays::decode("infoDisplay:x").unwrap_err(), "Index 2 out of bounds for length 2");
    }
}
