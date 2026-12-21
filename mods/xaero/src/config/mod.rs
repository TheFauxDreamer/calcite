//! XaeroLib's config system on the server: options, configs holding their values, the `.cfg` files they live in, and
//! the channels each mod keeps its options on.

pub mod cfg;
pub mod large;
pub mod value;

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

pub use value::{Kind, Large, Thrown, Value, thrown_text};

/// A validator an option was built with.
pub type Validator = Arc<dyn Fn(&Value) -> bool + Send + Sync>;

/// A `ConfigOption`: what the server needs of it, which is everything but how the client shows it.
#[derive(Clone)]
pub struct OptionDef {
    pub id: &'static str,
    pub kind: Kind,
    pub default: Value,
    /// `shouldSaveDefaultValue`: when false, a config holding the very default object leaves the option out of its file.
    pub save_default: bool,
    pub overridable: bool,
    pub skip_reset: bool,
    validator: Option<Validator>,
}

impl std::fmt::Debug for OptionDef {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("OptionDef").field("id", &self.id).field("kind", &self.kind).field("default", &self.default).finish_non_exhaustive()
    }
}

impl OptionDef {
    /// `ConfigOption.isValidValue`.
    pub fn is_valid(&self, value: &Value) -> bool {
        self.validator.as_ref().is_none_or(|validator| validator(value))
    }

    /// `ConfigOption.FinalBuilder` for a value of `kind`.
    pub fn plain(id: &'static str, kind: Kind, default: Value) -> Builder {
        Builder::new(id, kind, default, Indexing::None)
    }

    /// `BooleanConfigOption`: its valid values are `false` and `true`.
    pub fn boolean(id: &'static str, default: bool) -> Builder {
        Builder::new(id, Kind::Bool, Value::Bool(default), Indexing::Values(vec![Value::Bool(false), Value::Bool(true)]))
    }

    /// `RangeConfigOption`: whole numbers from `min` to `max`, checked as a range unless `range_validator(false)`.
    pub fn range(id: &'static str, default: i32, min: i32, max: i32) -> Builder {
        let mut builder = Builder::new(id, Kind::Int, Value::Int(default), Indexing::Values((min..=max).map(Value::Int).collect()));
        builder.range = Some((f64::from(min), f64::from(max)));
        builder.range_validator = true;
        builder
    }

    /// `IndexedConfigOption` of integers, with `value` giving the value at each index.
    pub fn indexed(id: &'static str, default: i32, min: i32, max: i32, value: fn(i32) -> i32) -> Builder {
        Builder::new(id, Kind::Int, Value::Int(default), Indexing::Values((min..=max).map(|index| Value::Int(value(index))).collect()))
    }

    /// `SteppedConfigOption`: doubles from `min` to `max` by `step`, floored to the precision of the three. Unless
    /// `range_validator(true)`, only the stepped values are valid, or whatever a custom validator accepts.
    pub fn stepped(id: &'static str, default: f64, min: f64, max: f64, step: f64) -> Builder {
        let precision = decimals(step, 5).max(decimals(min, 5)).max(decimals(max, 5));
        let count = ((max - min) / step).ceil() as i32;
        let values = (0..=count).map(|index| Value::Double(floor_to((min + f64::from(index) * step).min(max), precision))).collect();
        let mut builder = Builder::new(id, Kind::Double, Value::Double(default), Indexing::Values(values));
        builder.range = Some((min, max));
        builder
    }
}

/// `MathUtils.getDecimalCountAfterDot`.
fn decimals(number: f64, maximum: i32) -> i32 {
    let mut result = 0;
    while result <= maximum {
        let multiplied = number * 10f64.powi(result);
        if multiplied.floor() == multiplied {
            break;
        }
        result += 1;
    }
    result
}

/// `MathUtils.floor`.
fn floor_to(number: f64, decimals: i32) -> f64 {
    let shifter = 10f64.powi(decimals);
    (number * shifter).floor() / shifter
}

enum Indexing {
    None,
    /// An indexed option's values, which become its validator when it has none of its own.
    Values(Vec<Value>),
}

/// Builds an [`OptionDef`] the way the original's builders do, validators included.
pub struct Builder {
    id: &'static str,
    kind: Kind,
    default: Value,
    save_default: bool,
    overridable: bool,
    skip_reset: bool,
    validator: Option<Validator>,
    indexing: Indexing,
    range: Option<(f64, f64)>,
    range_validator: bool,
}

impl Builder {
    fn new(id: &'static str, kind: Kind, default: Value, indexing: Indexing) -> Builder {
        Builder { id, kind, default, save_default: true, overridable: true, skip_reset: false, validator: None, indexing, range: None, range_validator: false }
    }

    pub fn save_default(mut self, save: bool) -> Builder {
        self.save_default = save;
        self
    }

    pub fn overridable(mut self, overridable: bool) -> Builder {
        self.overridable = overridable;
        self
    }

    pub fn skip_reset(mut self, skip: bool) -> Builder {
        self.skip_reset = skip;
        self
    }

    pub fn validator(mut self, validator: impl Fn(&Value) -> bool + Send + Sync + 'static) -> Builder {
        self.validator = Some(Arc::new(validator));
        self
    }

    pub fn range_validator(mut self, on: bool) -> Builder {
        self.range_validator = on;
        self
    }

    pub fn build(self) -> OptionDef {
        let mut validator = self.validator;
        if self.range_validator
            && let Some((min, max)) = self.range
        {
            let in_range = move |value: &Value| match value {
                Value::Int(value) => f64::from(*value) >= min && f64::from(*value) <= max,
                Value::Double(value) => *value >= min && *value <= max,
                _ => false,
            };
            validator = Some(match validator {
                Some(base) => Arc::new(move |value: &Value| base(value) && in_range(value)),
                None => Arc::new(in_range),
            });
        }
        if validator.is_none()
            && let Indexing::Values(values) = self.indexing
        {
            validator = Some(Arc::new(move |value: &Value| values.iter().any(|valid| valid.same(value))));
        }
        OptionDef {
            id: self.id,
            kind: self.kind,
            default: self.default,
            save_default: self.save_default,
            overridable: self.overridable,
            skip_reset: self.skip_reset,
            validator,
        }
    }
}

/// A `ConfigOptionManager`: options by id, in the order they were registered.
#[derive(Debug, Clone, Default)]
pub struct Options {
    options: Vec<OptionDef>,
}

impl Options {
    pub fn register(&mut self, option: OptionDef) {
        assert!(self.get(option.id).is_none(), "Duplicate config option id!");
        self.options.push(option);
    }

    pub fn get(&self, id: &str) -> Option<&OptionDef> {
        self.options.iter().find(|option| option.id == id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &OptionDef> {
        self.options.iter()
    }
}

/// The options every channel's profiles have (`BuiltInProfiledConfigOptions`).
pub const PROFILE_NAME: &str = "profile_name";
pub const IGNORE_ENFORCEMENT_IF_EDITOR: &str = "ignore_enforcement_if_edit_permission";
/// The option every channel's common config has (`BuiltInPrimaryCommonConfigOptions`).
pub const DEFAULT_ENFORCED_PROFILE: &str = "default_enforced_profile";
pub const DEFAULT_PROFILE_ID: &str = "default";
const UNTITLED: &str = "Untitled";

fn name_like(value: &Value) -> bool {
    value.as_text().is_some_and(|text| !text.is_empty() && text.encode_utf16().count() <= 50)
}

pub fn profiled_builtins() -> [OptionDef; 2] {
    [
        OptionDef::plain(PROFILE_NAME, Kind::Text(50), Value::Text(UNTITLED.to_owned())).validator(name_like).skip_reset(true).overridable(false).build(),
        OptionDef::boolean(IGNORE_ENFORCEMENT_IF_EDITOR, false).build(),
    ]
}

pub fn primary_builtin() -> OptionDef {
    OptionDef::plain(DEFAULT_ENFORCED_PROFILE, Kind::Text(50), Value::Text(DEFAULT_PROFILE_ID.to_owned())).validator(name_like).build()
}

/// Why a [`Config::set`] threw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invalid(pub String);

/// What a successful [`Config::set`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Set {
    /// The value was already that, so no listener heard of it.
    Unchanged,
    Changed,
}

/// A `Config` or `ConfigProfile`: values by option, in the order they were first set.
#[derive(Debug, Clone)]
pub struct Config {
    /// `None` for a plain config, the id for a profile.
    pub profile_id: Option<String>,
    values: Vec<(&'static str, Value)>,
    allow_null: bool,
    removed_large: Vec<&'static str>,
    failed: HashMap<&'static str, String>,
}

impl Config {
    /// `Config.Builder.build`: a config that allows no nulls starts with every option's default, in their order.
    pub fn new(options: &Options, allow_null: bool) -> Config {
        let values = if allow_null { Vec::new() } else { options.iter().map(|option| (option.id, option.default.clone())).collect() };
        Config { profile_id: None, values, allow_null, removed_large: Vec::new(), failed: HashMap::new() }
    }

    /// `ConfigProfile.Builder.build`: a profile always has a name, first.
    pub fn profile(id: &str, options: &Options, allow_null: bool) -> Config {
        let mut config = Config::new(options, allow_null);
        config.profile_id = Some(id.to_owned());
        if !config.values.iter().any(|(option, _)| *option == PROFILE_NAME) {
            config.values.insert(0, (PROFILE_NAME, Value::Text(UNTITLED.to_owned())));
        }
        config
    }

    pub fn allows_null(&self) -> bool {
        self.allow_null
    }

    /// `Config.get`: nothing for an option whose file value failed, in a config that allows nulls.
    pub fn get(&self, option: &str) -> Option<&Value> {
        if self.allow_null && self.failed.contains_key(option) {
            return None;
        }
        self.values.iter().find(|(known, _)| *known == option).map(|(_, value)| value)
    }

    /// The profile's name (`ConfigProfile.getName`).
    pub fn name(&self) -> String {
        self.get(PROFILE_NAME).and_then(Value::as_text).unwrap_or(UNTITLED).to_owned()
    }

    /// `Config.set`, which throws for a null where nulls are not allowed and for a value the option rejects. A
    /// profile's name never becomes null: it falls back to `Untitled`.
    pub fn set(&mut self, option: &OptionDef, value: Option<Value>) -> Result<Set, Invalid> {
        let value = match value {
            None if self.profile_id.is_some() && option.id == PROFILE_NAME => Some(option.default.clone()),
            other => other,
        };
        if !self.allow_null && value.is_none() {
            return Err(Invalid("Null values not allowed in this config!".to_owned()));
        }
        if let Some(value) = &value
            && !option.is_valid(value)
        {
            return Err(Invalid(format!("The provided value is not valid for option {}", option.id)));
        }
        self.failed.remove(option.id);
        let position = self.values.iter().position(|(known, _)| *known == option.id);
        let previous = match (&value, position) {
            (Some(value), Some(index)) => Some(std::mem::replace(&mut self.values[index].1, value.clone())),
            (Some(value), None) => {
                self.values.push((option.id, value.clone()));
                None
            }
            (None, Some(index)) => Some(self.values.remove(index).1),
            (None, None) => None,
        };
        let same = match (&previous, &value) {
            (Some(previous), Some(value)) => previous.same(value),
            (None, None) => true,
            _ => false,
        };
        if same {
            return Ok(Set::Unchanged);
        }
        let large = option.kind.large_extension().is_some();
        if large && value.is_none() && !self.removed_large.contains(&option.id) {
            self.removed_large.push(option.id);
        }
        if large && previous.is_none() {
            self.removed_large.retain(|removed| *removed != option.id);
        }
        Ok(Set::Changed)
    }

    /// `Config.addFailedSerializedValue`: the option takes its default and keeps the text it could not read, to write
    /// back as it was.
    pub fn add_failed(&mut self, option: &OptionDef, text: &str) {
        let _ = self.set(option, Some(option.default.clone()));
        self.failed.insert(option.id, text.to_owned());
    }

    pub fn failed(&self, option: &str) -> Option<&str> {
        self.failed.get(option).map(String::as_str)
    }

    /// `Config.usedOptions`: the options holding a value, in order.
    pub fn used(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.values.iter().map(|(option, _)| *option)
    }

    pub fn removed_large(&self) -> &[&'static str] {
        &self.removed_large
    }

    /// `Config.postSave`.
    pub fn saved(&mut self) {
        self.removed_large.clear();
    }
}

/// The default object of a large option, which a config leaves out of its file when it holds that very object.
pub fn shared_default(cell: &'static OnceLock<Value>, make: fn() -> Large) -> Value {
    cell.get_or_init(|| Value::Large(Arc::new(make()))).clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> Options {
        let mut options = Options::default();
        for option in profiled_builtins() {
            options.register(option);
        }
        options.register(OptionDef::range("size", 2, 1, 4).build());
        options.register(OptionDef::stepped("scale", 1.0, 1.0, 3.0, 0.5).validator(|value| matches!(value, Value::Double(v) if *v > 0.0)).build());
        options.register(OptionDef::stepped("timer", 1000.0, 0.0, 10000.0, 100.0).build());
        options
    }

    #[test]
    fn options_validate_as_their_builders_do() {
        let options = options();
        let size = options.get("size").unwrap();
        assert!(size.is_valid(&Value::Int(4)) && !size.is_valid(&Value::Int(5)));
        let scale = options.get("scale").unwrap();
        assert!(scale.is_valid(&Value::Double(7.25)), "a custom validator replaces the stepped values");
        let timer = options.get("timer").unwrap();
        assert!(timer.is_valid(&Value::Double(300.0)) && !timer.is_valid(&Value::Double(350.0)));
        assert!(!options.get(PROFILE_NAME).unwrap().is_valid(&Value::Text(String::new())));
    }

    #[test]
    fn profiles_keep_values_in_the_order_they_were_set() {
        let options = options();
        let mut profile = Config::profile("p", &options, true);
        let size = options.get("size").unwrap();
        assert_eq!(profile.set(size, Some(Value::Int(3))), Ok(Set::Changed));
        assert_eq!(profile.set(size, Some(Value::Int(3))), Ok(Set::Unchanged));
        assert_eq!(profile.set(size, Some(Value::Int(9))), Err(Invalid("The provided value is not valid for option size".to_owned())));
        assert_eq!(profile.used().collect::<Vec<_>>(), vec![PROFILE_NAME, "size"]);
        let name = options.get(PROFILE_NAME).unwrap();
        assert_eq!(profile.set(name, Some(Value::Text("Mine".to_owned()))), Ok(Set::Changed));
        assert_eq!(profile.set(name, None), Ok(Set::Changed));
        assert_eq!(profile.name(), "Untitled");
        profile.add_failed(size, "abc");
        assert!(profile.get("size").is_none());
        assert_eq!(profile.failed("size"), Some("abc"));
    }
}
