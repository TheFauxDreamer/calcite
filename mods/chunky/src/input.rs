//! Chunky's argument parsing and number formatting (`Input`, `Formatting`).

/// `Input.tryInteger`: `Integer.parseInt`.
pub fn integer(text: &str) -> Option<i32> {
    calcite_java::parse_decimal_int(text)
}

/// `Input.tryLong`.
pub fn long(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.strip_prefix('+').unwrap_or(text).parse().ok()
}

/// `Input.tryDouble`: `Double.parseDouble`, which trims spaces and takes `NaN`, `Infinity` and a `d` or `f` suffix.
pub fn double(text: &str) -> Option<f64> {
    let trimmed = text.trim_matches(|character: char| character <= ' ');
    if trimmed.is_empty() {
        return None;
    }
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
                return None;
            }
            digits.parse::<f64>().ok()?
        }
    };
    Some(if negative { -magnitude } else { magnitude })
}

/// `Input.suffixValue`: chunks, thousands and regions.
fn suffix(character: char) -> Option<i32> {
    match character.to_ascii_lowercase() {
        'c' => Some(16),
        'k' => Some(1000),
        'r' => Some(512),
        _ => None,
    }
}

/// `Input.tryDoubleSuffixed`: a number, maybe ending in `c`, `k` or `r`.
pub fn double_suffixed(text: &str) -> Option<f64> {
    let last = text.chars().last()?;
    match suffix(last) {
        Some(multiplier) => double(&text[..text.len() - last.len_utf8()]).map(|value| value * f64::from(multiplier)),
        None => double(text),
    }
}

/// `Input.tryIntegerSuffixed`.
pub fn integer_suffixed(text: &str) -> Option<i32> {
    let last = text.chars().last()?;
    match suffix(last) {
        Some(multiplier) => integer(&text[..text.len() - last.len_utf8()]).map(|value| value.wrapping_mul(multiplier)),
        None => integer(text),
    }
}

/// `Input.trySign`: a leading `+` or `-`.
pub fn sign(text: &str) -> Option<f64> {
    match text.chars().next()? {
        '+' => Some(1.0),
        '-' => Some(-1.0),
        _ => None,
    }
}

/// `Input.isPastWorldLimit`.
pub fn past_world_limit(value: f64) -> bool {
    value.is_nan() || value.abs() > 3.0e7
}

/// `Formatting.number`: `DecimalFormat("#.##")`.
pub fn number(value: f64) -> String {
    // `#.##` keeps one integer digit: Java's `applyPattern` turns `#.` into `0.`.
    let text = calcite_java::format_decimal(value, 2);
    match text.strip_prefix('-') {
        Some(rest) if rest.starts_with('.') => format!("-0{rest}"),
        _ if text.starts_with('.') => format!("0{text}"),
        _ => text,
    }
}

/// `Formatting.worlds`: names without `minecraft:`.
pub fn worlds(names: &[String]) -> String {
    names.iter().map(|name| name.strip_prefix("minecraft:").unwrap_or(name)).collect::<Vec<_>>().join(", ")
}

/// `String.format("%.2f", ...)` and friends: half-up rounding of the exact value, as `Formatter` does.
pub fn fixed(value: f64, decimals: usize) -> String {
    calcite_java::format_fixed(value, decimals)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_parse_and_print_like_chunky() {
        assert_eq!(double_suffixed("2k"), Some(2000.0));
        assert_eq!(double_suffixed("3c"), Some(48.0));
        assert_eq!(double_suffixed("x"), None);
        assert_eq!(number(0.5), "0.5");
        assert_eq!(number(-0.25), "-0.25");
        assert_eq!(number(1500.0), "1500");
        assert_eq!(number(2.346), "2.35");
    }
}
