//! What Gson makes of a config file's values.

use serde_json::Value;

/// Gson's boolean: a JSON boolean, or a string `Boolean.parseBoolean` reads.
pub fn boolean(value: &Value) -> Result<bool, String> {
    match value {
        Value::Bool(flag) => Ok(*flag),
        Value::String(text) => Ok(text.eq_ignore_ascii_case("true")),
        other => Err(format!("Expected a boolean but was {other}")),
    }
}

/// Gson's int: a whole number, or a string holding one.
pub fn int(value: &Value) -> Result<i32, String> {
    let number = match value {
        Value::Number(number) => number.as_i64().or_else(|| number.as_f64().filter(|float| float.fract() == 0.0).map(|float| float as i64)),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    };
    number.and_then(|number| i32::try_from(number).ok()).ok_or_else(|| format!("Expected an int but was {value}"))
}

/// The text without the comments Gson's lenient reader skips.
pub fn without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut quoted = false;
    while let Some(character) = rest.chars().next() {
        if !quoted && (rest.starts_with("//") || character == '#') {
            rest = &rest[rest.find('\n').unwrap_or(rest.len())..];
            continue;
        }
        if !quoted && rest.starts_with("/*") {
            rest = rest[2..].find("*/").map_or("", |end| &rest[end + 4..]);
            continue;
        }
        let taken = if quoted && character == '\\' { rest.char_indices().nth(2).map_or(rest.len(), |(end, _)| end) } else { character.len_utf8() };
        quoted ^= character == '"';
        out.push_str(&rest[..taken]);
        rest = &rest[taken..];
    }
    out
}
