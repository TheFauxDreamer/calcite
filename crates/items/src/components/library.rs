//! The components of the libraries Better End is built on: BCLib, World Weaver and WunderLib.

use super::shared::{BLOCK_POS, BOOL, IDENTIFIER, INT, STRING, TEXT};
use crate::decode::{Context, decode};
use crate::read;
use crate::schema::{Bounds, Custom, Field, ListShape, Preset, Schema, defaulted, int_range, list, optional, required};
use crate::to_nbt::to_nbt;
use crate::value::Value;
use calcite_codec::DataResult;
use calcite_nbt::{Tag, write_any};
use calcite_protocol::{DecodeError, Reader};

/// `ByteBufCodecs.fromCodec`: a part of a component that goes over the wire as the NBT it is saved as.
struct AsNbt(&'static Schema);

impl Custom for AsNbt {
    fn decode<'a>(&self, context: &dyn Context, tag: &'a Tag) -> DataResult<'a, Value> {
        decode(context, self.0, tag)
    }

    fn write(&self, value: &Value, out: &mut Vec<u8>) {
        write_any(Some(&to_nbt(self.0, value)), out);
    }

    fn to_nbt(&self, value: &Value) -> Tag {
        to_nbt(self.0, value)
    }

    fn read(&self, reader: &mut Reader) -> Result<Value, DecodeError> {
        read::decoded(self.0, &read::tag(reader)?)
    }
}

static DAY_TIME: Schema = int_range(0, 23999);
static SPAN: Schema = Schema::Record(&[required("from", &DAY_TIME), required("to", &DAY_TIME)]);
static WEATHER: Schema = Schema::Enum(&[("clear", 0), ("rain", 1), ("thunder", 2)], crate::schema::EnumWire::Zero);
static WEATHERS: Schema = Schema::Checked { inner: &list(&WEATHER), check: each_weather_once };
static POINTER_WHEN_NBT: Schema = Schema::Record(&[optional("time", &SPAN), defaulted("weather", &WEATHERS, Preset::EmptyList)]);
static POINTER_WHEN: Schema = Schema::Custom(&AsNbt(&POINTER_WHEN_NBT));
static CONDITIONS_NBT: Schema = list(&Schema::Compound { flattened_first: false });
static CONDITIONS: Schema = Schema::Custom(&AsNbt(&CONDITIONS_NBT));

/// `StoryPointer`. Its conditions are kept as they are written.
pub static STORY_POINTER: Schema = Schema::Record(&[
    optional("npc", &IDENTIFIER),
    optional("label", &TEXT),
    optional("when", &POINTER_WHEN),
    always_unless_empty("condition", &CONDITIONS),
    defaulted("quiet", &BOOL, Preset::Bool(false)),
]);

pub static ENTANGLED_TARGET: Schema = Schema::Record(&[required("key", &STRING), optional("label", &TEXT)]);

static MAX_BLOCKS: Schema = int_range(64, 16384);
static HOME_RULES: Schema = Schema::Record(&[
    defaulted("enclosed", &BOOL, Preset::Bool(false)),
    optional("require_door", &BOOL),
    defaulted("min_volume", &INT, Preset::Int(0)),
    defaulted("min_beauty", &INT, Preset::Int(0)),
    defaulted("good_volume", &INT, Preset::Int(0)),
    defaulted("good_beauty", &INT, Preset::Int(0)),
    defaulted("max_blocks", &MAX_BLOCKS, Preset::Int(2048)),
    defaulted("migrate", &BOOL, Preset::Bool(false)),
    optional("beauty_rules", &IDENTIFIER),
]);
pub static HOME_FOR: Schema = Schema::Record(&[required("npc", &IDENTIFIER), optional("quest", &IDENTIFIER), defaulted("rules", &HOME_RULES, Preset::Built(no_rules))]);

pub static STORY_INVITATION: Schema = Schema::Record(&[required("dimension", &IDENTIFIER), required("bed", &BLOCK_POS)]);

static FRAME: Schema = int_range(0, 63);
/// `DiscoBlocks.FRAMES`: the wire doesn't check how many there are.
pub static DISCO_FRAMES: Schema = Schema::List(ListShape { element: &FRAME, min: 1, max: 64, bounds: Bounds::Range, distinct: false, counted: true });

const fn always_unless_empty(name: &'static str, schema: &'static Schema) -> Field {
    defaulted(name, schema, Preset::EmptyList)
}

fn no_rules() -> Value {
    crate::read::decoded(&HOME_RULES, &Tag::Compound(calcite_nbt::Compound::new())).expect("every rule has a default")
}

fn each_weather_once(value: &Value) -> Result<(), String> {
    let Value::List(weathers) = value else {
        return Ok(());
    };
    let twice = weathers.iter().enumerate().any(|(index, weather)| weathers[..index].contains(weather));
    if twice { Err("A weather is listed twice".to_owned()) } else { Ok(()) }
}
