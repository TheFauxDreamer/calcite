use std::fmt::Write;
use std::path::Path;

use serde_json::Value;

use crate::extractor::Extraction;

pub const EXTRACTION: Extraction = Extraction { source: "build/AttributeDefaults.java", outputs: &["attributes.json"] };

/// An attribute's name in `attribute_ids`: a mod's keeps its namespace.
pub fn constant(name: &str) -> String {
    name.strip_prefix("minecraft:").unwrap_or(name).replace([':', '.', '/'], "_").to_uppercase()
}

pub fn generate(out_dir: &Path, out: &mut String) {
    let extracted = out_dir.join(EXTRACTION.outputs[0]);
    let text = std::fs::read_to_string(&extracted).expect("the extractor wrote its output");
    let output: Value = serde_json::from_str(&text).expect("extracted attributes are JSON");
    let attributes = output["attributes"].as_array().expect("the attributes are a list");
    let suppliers = output["suppliers"].as_array().expect("the suppliers are a list");
    let bits = |entry: &Value, key: &str| -> String {
        let bits: i64 = entry[key]
            .as_str()
            .and_then(|bits| bits.parse().ok())
            .unwrap_or_else(|| panic!("attribute {entry} lacks {key}"));
        format!("f64::from_bits({bits}u64)", bits = bits as u64)
    };
    let mut table = String::new();
    let mut ids = String::new();
    for (id, entry) in attributes.iter().enumerate() {
        let name = entry["id"].as_str().expect("attribute ids are text");
        let constant = constant(name);
        write!(ids, "pub const {constant}: usize = {id};").expect("writing to a string");
        write!(
            table,
            "AttributeDefinition {{ name: {:?}, description: {:?}, default: {}, min: {}, max: {}, syncable: {} }},",
            name,
            entry["description"].as_str().expect("descriptions are text"),
            bits(entry, "default"),
            bits(entry, "min"),
            bits(entry, "max"),
            entry["syncable"].as_bool().expect("syncable is a flag"),
        )
        .expect("writing to a string");
    }
    writeln!(
        out,
        "pub static ATTRIBUTES: [AttributeDefinition; {}] = [{table}];",
        attributes.len()
    )
    .expect("writing to a string");
    writeln!(out, "pub mod attribute_ids {{ {ids} }}").expect("writing to a string");
    let mut bases = String::new();
    for supplier in suppliers {
        let values: Vec<String> = supplier
            .as_array()
            .expect("a supplier is a list")
            .iter()
            .map(|base| match base.as_str() {
                Some(bits) => {
                    let bits: i64 = bits.parse().expect("base values are double bits");
                    format!("Some(f64::from_bits({}u64))", bits as u64)
                }
                None => "None".to_owned(),
            })
            .collect();
        write!(bases, "&[{}],", values.join(",")).expect("writing to a string");
    }
    writeln!(
        out,
        "pub static ATTRIBUTE_SUPPLIERS: [&[Option<f64>]; {}] = [{bases}];",
        suppliers.len()
    )
    .expect("writing to a string");
}
