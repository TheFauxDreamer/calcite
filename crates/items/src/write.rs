use calcite_nbt::write_any;
use calcite_protocol::write_varint;

use crate::patch;
use crate::schema::{IntWire, Schema};
use crate::value::Value;

pub fn write(schema: &Schema, value: &Value, out: &mut Vec<u8>) {
    match (schema, value) {
        (Schema::Unit, _) => {}
        (Schema::Bool, Value::Bool(value)) => out.push(u8::from(*value)),
        (
            Schema::Int {
                wire: IntWire::Fixed,
                ..
            },
            Value::Int(value),
        ) => out.extend_from_slice(&value.to_be_bytes()),
        (Schema::Int { .. } | Schema::UnsignedByte, Value::Int(value)) => write_varint(out, *value),
        (Schema::Long, Value::Long(value)) => out.extend_from_slice(&value.to_be_bytes()),
        (Schema::Float(_), Value::Float(value)) => out.extend_from_slice(&value.to_be_bytes()),
        (Schema::Double, Value::Double(value)) => out.extend_from_slice(&value.to_be_bytes()),
        (Schema::String { .. } | Schema::Identifier, Value::String(text)) => string(text, out),
        (Schema::Text, Value::Nbt(tag)) => write_any(Some(tag), out),
        // As the client gets it from a `CompoundTag`, which is a `HashMap`.
        (Schema::Compound { .. }, Value::Nbt(tag)) => write_any(Some(&tag.clone().into_java_order()), out),
        (Schema::Ints { packed: false, .. }, Value::List(values)) => {
            for value in values {
                out.extend_from_slice(&int(value).to_be_bytes());
            }
        }
        (Schema::Ints { packed: true, .. }, Value::List(values)) => {
            let [x, y, z] = [0, 1, 2].map(|index| i64::from(int(&values[index])));
            let packed = ((x & 0x3FF_FFFF) << 38) | ((z & 0x3FF_FFFF) << 12) | (y & 0xFFF);
            out.extend_from_slice(&packed.to_be_bytes());
        }
        (Schema::Item, Value::Reference(id)) => write_varint(out, *id as i32),
        (Schema::Reference { holder, .. }, Value::Reference(id)) => {
            write_varint(out, *id as i32 + i32::from(*holder));
        }
        (Schema::Holder { .. }, Value::Reference(id)) => write_varint(out, *id as i32 + 1),
        (Schema::Holder { inline, .. }, Value::Inline(value)) => {
            write_varint(out, 0);
            write(inline, value, out);
        }
        (Schema::HolderSet { .. }, Value::Named(tag)) => {
            write_varint(out, 0);
            string(tag, out);
        }
        (Schema::HolderSet { .. }, Value::List(entries)) => {
            write_varint(out, entries.len() as i32 + 1);
            for entry in entries {
                write_varint(out, reference(entry) as i32);
            }
        }
        (Schema::Enum(names, _), Value::Enum(index)) => write_varint(out, names[*index as usize].1),
        (Schema::List(shape) | Schema::CompactList(shape), Value::List(values)) => {
            if shape.counted {
                write_varint(out, values.len() as i32);
            }
            for value in values {
                write(shape.element, value, out);
            }
        }
        (Schema::Map { key, value: element }, Value::Map(entries)) => {
            write_varint(out, entries.len() as i32);
            for (entry_key, entry_value) in entries {
                write(key, entry_key, out);
                write(element, entry_value, out);
            }
        }
        (Schema::Record(fields), Value::Record(values)) => {
            for (field, value) in fields.iter().zip(values) {
                if field.presence.optional_on_wire() {
                    out.push(u8::from(!value.is_absent()));
                    if value.is_absent() {
                        continue;
                    }
                }
                write(field.schema, value, out);
            }
        }
        (Schema::Either { first, tagged: false, .. }, value) => write(first, value, out),
        (Schema::Either { first, second, .. }, Value::Choice(side, value)) => {
            out.push(u8::from(*side == 0));
            write(if *side == 0 { first } else { second }, value, out);
        }
        (Schema::Legacy { inner, .. } | Schema::Checked { inner, .. } | Schema::Lift { inner, .. }, value) => write(inner, value, out),
        (Schema::Dispatch { cases, .. }, Value::Choice(index, value)) => {
            let case = &cases[*index as usize];
            write_varint(out, case.wire);
            write(case.body, value, out);
        }
        (Schema::Components { exact }, Value::Patch(components)) => {
            patch::write(components, *exact, out);
        }
        (Schema::Custom(custom), value) => custom.write(value, out),
        _ => unreachable!("an item value does not match the schema it was decoded with"),
    }
}

pub fn string(text: &str, out: &mut Vec<u8>) {
    write_varint(out, text.len() as i32);
    out.extend_from_slice(text.as_bytes());
}

fn int(value: &Value) -> i32 {
    match value {
        Value::Int(value) => *value,
        _ => unreachable!("an int list holds only ints"),
    }
}

pub fn reference(value: &Value) -> u32 {
    match value {
        Value::Reference(id) => *id,
        _ => unreachable!("a holder set holds only references"),
    }
}
