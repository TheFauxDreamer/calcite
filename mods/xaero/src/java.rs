//! The bits of the Java library Xaero's code leans on, with their quirks and their exception messages.

/// The namespace `Identifier.parse` puts in front of a bare path.
const DEFAULT_NAMESPACE: &str = "minecraft";

/// `Identifier.parse(text).toString()`, or the message of the `IdentifierException` it throws.
pub fn parse_identifier(text: &str) -> Result<String, String> {
    let (namespace, path) = match text.split_once(':') {
        Some(("", path)) => (DEFAULT_NAMESPACE, path),
        Some(parts) => parts,
        None => (DEFAULT_NAMESPACE, text),
    };
    let namespace_valid = namespace != ".." && namespace.bytes().all(|byte| matches!(byte, b'_' | b'-' | b'a'..=b'z' | b'0'..=b'9' | b'.'));
    if !namespace_valid {
        return Err(escape(&format!("Non [a-z0-9_.-] character in namespace of identifier: {namespace}:{path}")));
    }
    if !path.bytes().all(|byte| matches!(byte, b'_' | b'-' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'/')) {
        return Err(escape(&format!("Non [a-z0-9/._-] character in path of location: {namespace}:{path}")));
    }
    Ok(format!("{namespace}:{path}"))
}

/// `StringEscapeUtils.escapeJava`, which `IdentifierException` runs its message through.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            ' '..='\u{7f}' => out.push(character),
            _ => {
                let mut units = [0; 2];
                for unit in character.encode_utf16(&mut units) {
                    out.push_str(&format!("\\u{unit:04X}"));
                }
            }
        }
    }
    out
}

/// `Integer.parseInt`, or its `NumberFormatException` message.
pub fn parse_int(text: &str) -> Result<i32, String> {
    calcite_java::parse_decimal_int(text).ok_or_else(|| format!("For input string: \"{text}\""))
}

/// `Double.parseDouble`, or its `NumberFormatException` message: Java trims control characters and spaces, takes `NaN`
/// and `Infinity` with a sign, and a float or double suffix.
pub fn parse_double(text: &str) -> Result<f64, String> {
    let trimmed = text.trim_matches(|character: char| character <= ' ');
    if trimmed.is_empty() {
        return Err("empty String".to_owned());
    }
    let failure = || format!("For input string: \"{text}\"");
    let (negative, unsigned) = match trimmed.as_bytes()[0] {
        b'-' => (true, &trimmed[1..]),
        b'+' => (false, &trimmed[1..]),
        _ => (false, trimmed),
    };
    let magnitude = match unsigned {
        "NaN" => f64::NAN,
        "Infinity" => f64::INFINITY,
        _ => {
            let digits = unsigned.strip_suffix(['f', 'F', 'd', 'D']).unwrap_or(unsigned);
            let well_formed = !digits.is_empty()
                && digits.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-'))
                && digits.bytes().next().is_some_and(|byte| byte.is_ascii_digit() || byte == b'.');
            if !well_formed {
                return Err(failure());
            }
            digits.parse::<f64>().map_err(|_| failure())?
        }
    };
    Ok(if negative { -magnitude } else { magnitude })
}

/// `Double.toString`, as `d + ""` writes a double.
pub fn double_text(value: f64) -> String {
    calcite_java::double_to_string(value)
}

/// `String.split` with a separator that is no regex special character: the empty strings at the end are dropped, and
/// an empty string splits into itself.
pub fn split(text: &str, separator: char) -> Vec<&str> {
    if text.is_empty() {
        return vec![""];
    }
    let mut parts: Vec<&str> = text.split(separator).collect();
    while parts.last().is_some_and(|part| part.is_empty()) {
        parts.pop();
    }
    parts
}

/// The order a Java `HashMap<String, _>` that got these keys one by one iterates them in.
pub fn string_map_order<'a>(keys: &[&'a str]) -> Vec<&'a str> {
    let hashes: Vec<i32> = keys.iter().map(|key| calcite_java::string_hash(key)).collect();
    calcite_java::hash_map_order(&hashes).into_iter().map(|index| keys[index]).collect()
}

/// The order a Java `HashMap<Identifier, _>` that got these identifiers one by one iterates them in.
pub fn identifier_map_order<'a>(identifiers: &[&'a str]) -> Vec<&'a str> {
    let hashes: Vec<i32> = identifiers.iter().map(|identifier| calcite_java::identifier_hash(identifier)).collect();
    calcite_java::hash_map_order(&hashes).into_iter().map(|index| identifiers[index]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_parse_like_minecraft() {
        assert_eq!(parse_identifier("stone"), Ok("minecraft:stone".to_owned()));
        assert_eq!(parse_identifier(":stone"), Ok("minecraft:stone".to_owned()));
        assert_eq!(parse_identifier("a:b/c"), Ok("a:b/c".to_owned()));
        assert_eq!(parse_identifier("A:b"), Err("Non [a-z0-9_.-] character in namespace of identifier: A:b".to_owned()));
        assert_eq!(parse_identifier("a:b:c"), Err("Non [a-z0-9/._-] character in path of location: a:b:c".to_owned()));
    }

    #[test]
    fn doubles_parse_like_java() {
        assert_eq!(parse_double(" 1.5 "), Ok(1.5));
        assert_eq!(parse_double("2d"), Ok(2.0));
        assert_eq!(parse_double("-Infinity"), Ok(f64::NEG_INFINITY));
        assert!(parse_double("NaN").is_ok_and(f64::is_nan));
        assert_eq!(parse_double("inf"), Err("For input string: \"inf\"".to_owned()));
        assert_eq!(parse_double(""), Err("empty String".to_owned()));
        assert_eq!(double_text(100.0), "100.0");
    }

    #[test]
    fn split_drops_trailing_empty_parts() {
        assert_eq!(split("a:b::", ':'), vec!["a", "b"]);
        assert_eq!(split(":a", ':'), vec!["", "a"]);
        assert_eq!(split("", ':'), vec![""]);
        assert_eq!(split(":::", ':'), Vec::<&str>::new());
    }
}
