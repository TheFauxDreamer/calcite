use std::collections::BTreeMap;

use serde_json::{Map, Value};

pub fn read(language: &str, deprecated: &str) -> Result<Vec<(&'static str, &'static str)>, String> {
    let mut translations = BTreeMap::new();
    for (key, value) in object(language, "en_us.json")? {
        let text = value.as_str().ok_or_else(|| format!("translation {key} is not text"))?;
        let text = supported_formats(text);
        translations.insert(key, text);
    }
    let deprecated = object(deprecated, "deprecated.json")?;
    for key in deprecated.get("removed").and_then(Value::as_array).ok_or("deprecated.json lists no removed keys")? {
        translations.remove(key.as_str().ok_or("deprecated.json has a removed key that is not text")?);
    }
    for (from, to) in deprecated.get("renamed").and_then(Value::as_object).ok_or("deprecated.json maps no renamed keys")? {
        let to = to.as_str().ok_or("deprecated.json has a renamed key that is not text")?;
        match translations.remove(from) {
            Some(text) => {
                translations.insert(to.to_owned(), text);
            }
            None => {
                translations.remove(to);
            }
        }
    }
    // Fabric API's LanguageMixin: the mods' text goes on top, after the deprecations, already read as vanilla reads it.
    for (key, text) in calcite_data::mod_translations() {
        translations.insert((*key).to_owned(), (*text).to_owned());
    }
    Ok(translations.into_iter().map(|(key, text)| (&*key.leak(), &*text.leak())).collect())
}

fn object(text: &str, name: &str) -> Result<Map<String, Value>, String> {
    match serde_json::from_str(text) {
        Ok(Value::Object(object)) => Ok(object),
        Ok(_) => Err(format!("{name} is not a JSON object")),
        Err(error) => Err(format!("{name}: {error}")),
    }
}

fn supported_formats(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'%' {
            index += 1;
            continue;
        }
        let digits_end = skip(bytes, index + 1, |byte| byte.is_ascii_digit());
        let position_end = if digits_end > index + 1 && bytes.get(digits_end) == Some(&b'$') { digits_end + 1 } else { index + 1 };
        let width_end = skip(bytes, position_end, |byte| byte.is_ascii_digit() || byte == b'.');
        if matches!(bytes.get(width_end), Some(b'd' | b'f')) {
            out.push_str(&text[copied..index]);
            out.push('%');
            out.push_str(&text[index + 1..position_end]);
            out.push('s');
            copied = width_end + 1;
            index = width_end + 1;
        } else {
            index += 1;
        }
    }
    out.push_str(&text[copied..]);
    out
}

fn skip(bytes: &[u8], from: usize, keep: impl Fn(u8) -> bool) -> usize {
    let mut index = from;
    while index < bytes.len() && keep(bytes[index]) {
        index += 1;
    }
    index
}
