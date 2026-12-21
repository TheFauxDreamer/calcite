//! Config option values and the two ways XaeroLib writes them: as text in `.cfg` files (`ConfigValueIOCodec`) and as NBT
//! in packets (`ConfigValueSyncCodec`).

use std::sync::Arc;

use calcite_mod_api::nbt::Tag;

use super::large::{InfoDisplays, RadarCategory};
use crate::java;

/// A value an option holds. Java compares them with `Objects.equals`: see [`Value::same`].
#[derive(Debug, Clone)]
pub enum Value {
    Bool(bool),
    Int(i32),
    Double(f64),
    Text(String),
    /// An `Identifier`, as `toString` writes it.
    Id(String),
    /// A `LinkedHashSet<Identifier>`: no duplicates, in the order they were added.
    IdSet(Vec<String>),
    /// A value large enough to live in its own file. Java never overrides `equals` for these, so two are the same only
    /// when they are the same object, which the `Arc` stands for.
    Large(Arc<Large>),
}

#[derive(Debug)]
pub enum Large {
    Radar(RadarCategory),
    InfoDisplays(InfoDisplays),
}

impl Value {
    /// `Objects.equals`: doubles by their bits, as `Double.equals` compares them, sets in any order, large values by
    /// identity.
    pub fn same(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Int(a), Value::Int(b)) => a == b,
            (Value::Double(a), Value::Double(b)) => double_bits(*a) == double_bits(*b),
            (Value::Text(a), Value::Text(b)) | (Value::Id(a), Value::Id(b)) => a == b,
            (Value::IdSet(a), Value::IdSet(b)) => a.len() == b.len() && a.iter().all(|id| b.contains(id)),
            (Value::Large(a), Value::Large(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_text(&self) -> Option<&str> {
        match self {
            Value::Text(text) | Value::Id(text) => Some(text),
            _ => None,
        }
    }
}

/// `Double.doubleToLongBits`: every NaN is the same NaN.
fn double_bits(value: f64) -> u64 {
    if value.is_nan() { f64::NAN.to_bits() } else { value.to_bits() }
}

/// An exception's message, which Java prints as `null` when there is none.
pub type Thrown = Option<String>;

pub fn thrown_text(thrown: &Thrown) -> &str {
    thrown.as_deref().unwrap_or("null")
}

/// An option's `ConfigValueType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Bool,
    Int,
    Double,
    /// A string of at most this many characters in a file.
    Text(usize),
    Id,
    /// A set of identifiers, written `[a, b]`.
    IdSet,
    /// The minimap's radar categories, saved to a `.json` file of their own.
    Radar,
    /// The minimap's info displays, saved to a `.txt` file of their own.
    InfoDisplays,
}

const UNLIMITED: usize = i32::MAX as usize;
const IDENTIFIER_LENGTH: usize = 200;
const SEPARATOR: char = ',';
/// What a separator inside an element is written as. The original compares a `String` with a `Character` to pick the
/// escape, which is never equal, so it is always this one.
const SEPARATOR_ESCAPE: &str = "§sep§";

impl Kind {
    /// The longest text the file codec reads or writes; longer throws an `IllegalArgumentException` without a message.
    pub fn max_length(self) -> usize {
        match self {
            Kind::Bool => 5,
            Kind::Int => "-2147483648".len(),
            Kind::Double => 100,
            Kind::Text(max) => max,
            Kind::Id => IDENTIFIER_LENGTH,
            Kind::IdSet | Kind::Radar | Kind::InfoDisplays => UNLIMITED,
        }
    }

    /// The extension of the file a large value lives in.
    pub fn large_extension(self) -> Option<&'static str> {
        match self {
            Kind::Radar => Some(".json"),
            Kind::InfoDisplays => Some(".txt"),
            _ => None,
        }
    }

    /// `ConfigValueIOCodec.encode`, leaving out the large values' files: the text the value is written as.
    pub fn encode_text(self, value: &Value) -> Result<String, Thrown> {
        let text = match (self, value) {
            (Kind::Bool, Value::Bool(value)) => value.to_string(),
            (Kind::Int, Value::Int(value)) => value.to_string(),
            (Kind::Double, Value::Double(value)) => java::double_text(*value),
            (Kind::Text(_), Value::Text(text)) | (Kind::Id, Value::Id(text)) => text.clone(),
            (Kind::IdSet, Value::IdSet(ids)) => {
                let mut out = String::from("[");
                let mut first = true;
                for id in ids {
                    let encoded = Kind::Id.encode_text(&Value::Id(id.clone()))?;
                    if encoded.is_empty() {
                        continue;
                    }
                    if !first {
                        out.push_str(", ");
                    }
                    out.push_str(&encoded.replace(SEPARATOR, SEPARATOR_ESCAPE));
                    first = false;
                }
                out.push(']');
                out
            }
            (Kind::Radar, Value::Large(large)) => match large.as_ref() {
                Large::Radar(category) => category.to_json(),
                Large::InfoDisplays(_) => return Err(None),
            },
            (Kind::InfoDisplays, Value::Large(large)) => match large.as_ref() {
                Large::InfoDisplays(displays) => displays.encode(),
                Large::Radar(_) => return Err(None),
            },
            _ => return Err(None),
        };
        if text.encode_utf16().count() > self.max_length() {
            return Err(None);
        }
        Ok(text)
    }

    /// `ConfigValueIOCodec.decode`, leaving out the large values' files: the value, `None` where the decoder answers
    /// `null`, or the exception's message.
    pub fn decode_text(self, text: &str) -> Result<Option<Value>, Thrown> {
        if text.encode_utf16().count() > self.max_length() {
            return Err(None);
        }
        Ok(Some(match self {
            Kind::Bool => Value::Bool(text == "true"),
            Kind::Int => Value::Int(java::parse_int(text).map_err(Some)?),
            Kind::Double => Value::Double(java::parse_double(text).map_err(Some)?),
            Kind::Text(_) => Value::Text(text.to_owned()),
            Kind::Id => Value::Id(java::parse_identifier(text).map_err(Some)?),
            Kind::IdSet => {
                if text == "[" {
                    return Err(Some("begin 1, end 0, length 1".to_owned()));
                }
                let inner = if text.starts_with('[') && text.ends_with(']') { &text[1..text.len() - 1] } else { text };
                let mut ids: Vec<String> = Vec::new();
                for element in java::split(inner, SEPARATOR) {
                    let element = element.replace(SEPARATOR_ESCAPE, ",");
                    let element = element.trim_matches(|character: char| character <= ' ');
                    if element.is_empty() {
                        continue;
                    }
                    let Some(Value::Id(id)) = Kind::Id.decode_text(element)? else {
                        return Ok(None);
                    };
                    if !ids.contains(&id) {
                        ids.push(id);
                    }
                }
                Value::IdSet(ids)
            }
            Kind::Radar => Value::Large(Arc::new(Large::Radar(RadarCategory::from_json(text).map_err(Some)?))),
            Kind::InfoDisplays => Value::Large(Arc::new(Large::InfoDisplays(InfoDisplays::decode(text).map_err(Some)?))),
        }))
    }

    /// `ConfigValueSyncCodec.encode`: the value as NBT.
    pub fn encode_tag(self, value: &Value) -> Tag {
        match value {
            Value::Bool(value) => Tag::Byte(i8::from(*value)),
            Value::Int(value) => Tag::Int(*value),
            Value::Double(value) => Tag::Double(*value),
            Value::Text(text) | Value::Id(text) => Tag::String(text.clone()),
            Value::IdSet(ids) => Tag::List(ids.iter().map(|id| Tag::String(id.clone())).collect()),
            Value::Large(large) => match large.as_ref() {
                Large::Radar(category) => Tag::Compound(category.to_compound()),
                Large::InfoDisplays(displays) => Tag::Compound(displays.to_compound()),
            },
        }
    }

    /// `ConfigValueSyncCodec.decode` as `CommonConfigChannelSynchronizer.decodeOptionValue` calls it: `None` for a tag
    /// of the wrong type or one the decoder throws on.
    pub fn decode_tag(self, tag: &Tag) -> Option<Value> {
        match (self, tag) {
            (Kind::Bool, Tag::Byte(value)) => Some(Value::Bool(*value == 1)),
            (Kind::Int, Tag::Int(value)) => Some(Value::Int(*value)),
            (Kind::Double, Tag::Double(value)) => Some(Value::Double(*value)),
            (Kind::Text(_), Tag::String(text)) => Some(Value::Text(text.clone())),
            (Kind::Id, Tag::String(text)) => java::parse_identifier(text).ok().map(Value::Id),
            (Kind::IdSet, Tag::List(elements)) => {
                let mut ids: Vec<String> = Vec::new();
                for element in elements {
                    let Tag::String(text) = element else {
                        return None;
                    };
                    let id = java::parse_identifier(text).ok()?;
                    if !ids.contains(&id) {
                        ids.push(id);
                    }
                }
                Some(Value::IdSet(ids))
            }
            (Kind::Radar, Tag::Compound(compound)) => RadarCategory::from_compound(compound).map(|category| Value::Large(Arc::new(Large::Radar(category)))),
            (Kind::InfoDisplays, Tag::Compound(compound)) => Some(Value::Large(Arc::new(Large::InfoDisplays(InfoDisplays::from_compound(compound))))),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifier_sets_read_and_write_like_the_list_codec() {
        let set = Kind::IdSet.decode_text("[overworld, minecraft:the_nether,, overworld]").unwrap().unwrap();
        assert!(matches!(&set, Value::IdSet(ids) if ids == &["minecraft:overworld", "minecraft:the_nether"]));
        assert_eq!(Kind::IdSet.encode_text(&set), Ok("[minecraft:overworld, minecraft:the_nether]".to_owned()));
        assert_eq!(Kind::IdSet.encode_text(&Value::IdSet(Vec::new())), Ok("[]".to_owned()));
        assert!(Kind::IdSet.decode_text("[Bad]").is_err());
    }

    #[test]
    fn values_compare_as_java_objects_do() {
        assert!(Value::IdSet(vec!["a:b".into(), "c:d".into()]).same(&Value::IdSet(vec!["c:d".into(), "a:b".into()])));
        assert!(Value::Double(f64::NAN).same(&Value::Double(f64::NAN)));
        assert!(!Value::Double(0.0).same(&Value::Double(-0.0)));
    }

    #[test]
    fn text_longer_than_the_codec_allows_throws() {
        assert!(matches!(Kind::Text(3).decode_text("abcd"), Err(None)));
        assert!(matches!(Kind::Bool.decode_text("yes"), Ok(Some(Value::Bool(false)))));
        assert!(matches!(Kind::Bool.decode_text("falsey"), Err(None)));
    }
}
