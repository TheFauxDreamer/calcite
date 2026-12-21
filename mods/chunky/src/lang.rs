//! Chunky's messages (`Translator`): its own language files, English as the fallback, `String.format` with `%s`.

use std::collections::HashMap;

/// The language files Chunky ships, by code.
const FILES: [(&str, &str); 28] = [
    ("bg", include_str!("../lang/bg.json")),
    ("bs", include_str!("../lang/bs.json")),
    ("cs", include_str!("../lang/cs.json")),
    ("de", include_str!("../lang/de.json")),
    ("en", include_str!("../lang/en.json")),
    ("es", include_str!("../lang/es.json")),
    ("es_AR", include_str!("../lang/es_AR.json")),
    ("fi", include_str!("../lang/fi.json")),
    ("fr", include_str!("../lang/fr.json")),
    ("he", include_str!("../lang/he.json")),
    ("hi", include_str!("../lang/hi.json")),
    ("hr", include_str!("../lang/hr.json")),
    ("it", include_str!("../lang/it.json")),
    ("ja", include_str!("../lang/ja.json")),
    ("ko", include_str!("../lang/ko.json")),
    ("nl", include_str!("../lang/nl.json")),
    ("no", include_str!("../lang/no.json")),
    ("pl", include_str!("../lang/pl.json")),
    ("pt", include_str!("../lang/pt.json")),
    ("pt_BR", include_str!("../lang/pt_BR.json")),
    ("ru", include_str!("../lang/ru.json")),
    ("sr_CS", include_str!("../lang/sr_CS.json")),
    ("tr", include_str!("../lang/tr.json")),
    ("uk", include_str!("../lang/uk.json")),
    ("vi", include_str!("../lang/vi.json")),
    ("zh_CN", include_str!("../lang/zh_CN.json")),
    ("zh_HK", include_str!("../lang/zh_HK.json")),
    ("zh_TW", include_str!("../lang/zh_TW.json")),
];

const PREFIX: &str = "[Chunky] ";

fn load(code: &str) -> HashMap<String, String> {
    FILES
        .iter()
        .find(|(known, _)| *known == code)
        .and_then(|(_, text)| serde_json::from_str(text).ok())
        .unwrap_or_default()
}

/// `Translator.isValidLanguage`.
pub fn is_valid(code: &str) -> bool {
    FILES.iter().any(|(known, _)| *known == code)
}

pub struct Lang {
    chosen: HashMap<String, String>,
    fallback: HashMap<String, String>,
}

impl Lang {
    pub fn new(code: &str) -> Lang {
        Lang { chosen: load(code), fallback: load("en") }
    }

    /// `Translator.getMessage`: the chosen language's text, else English, else the key.
    pub fn message<'a>(&'a self, key: &'a str) -> &'a str {
        self.chosen.get(key).or_else(|| self.fallback.get(key)).map_or(key, String::as_str)
    }

    /// `Translator.translateKey`.
    pub fn translate(&self, key: &str, prefixed: bool, args: &[String]) -> String {
        let mut out = if prefixed { PREFIX.to_owned() } else { String::new() };
        out.push_str(&format(self.message(key), args));
        out
    }
}

/// `String.format` for the `%s` and `%%` Chunky's messages use, with `%n$s` for good measure.
pub fn format(pattern: &str, args: &[String]) -> String {
    let mut out = String::new();
    let mut next = 0;
    let mut chars = pattern.chars().peekable();
    while let Some(character) = chars.next() {
        if character != '%' {
            out.push(character);
            continue;
        }
        let mut index = String::new();
        while let Some(digit) = chars.peek().filter(|digit| digit.is_ascii_digit()) {
            index.push(*digit);
            chars.next();
        }
        let explicit = if chars.peek() == Some(&'$') && !index.is_empty() {
            chars.next();
            index.parse::<usize>().ok()
        } else {
            None
        };
        match chars.next() {
            Some('%') => out.push('%'),
            Some('n') => out.push('\n'),
            Some('s' | 'd') => {
                let at = explicit.map_or_else(
                    || {
                        next += 1;
                        next - 1
                    },
                    |position| position - 1,
                );
                out.push_str(args.get(at).map_or("null", String::as_str));
            }
            Some(other) => {
                out.push('%');
                out.push_str(&index);
                out.push(other);
            }
            None => out.push('%'),
        }
    }
    out
}

/// For players: `&` colour codes become `§` ones (`FabricPlayer.formatColored`).
pub fn colored(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    for (index, character) in chars.iter().enumerate() {
        if *character == '&' && chars.get(index + 1).is_some_and(|code| is_code(*code)) {
            out.push('§');
        } else {
            out.push(*character);
        }
    }
    out
}

/// For the console and other senders: `&` colour codes are dropped (`FabricSender.sendMessage`).
pub fn stripped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        if chars[index] == '&' && chars.get(index + 1).is_some_and(|code| is_code(*code)) {
            index += 2;
            continue;
        }
        out.push(chars[index]);
        index += 1;
    }
    out
}

fn is_code(code: char) -> bool {
    matches!(code.to_ascii_lowercase(), '0'..='9' | 'a'..='f' | 'k'..='o' | 'r')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_format_like_java() {
        let lang = Lang::new("en");
        let update = lang.translate("task_update", true, &["minecraft:overworld", "5", "1.23", "0", "00", "04", "10.0", "1", "2"].map(str::to_owned));
        assert_eq!(update, "[Chunky] Task running for minecraft:overworld. Processed: 5 chunks (1.23%), ETA: 0:00:04, Rate: 10.0 cps, Current: 1, 2");
        assert_eq!(stripped("&cWarning: &x"), "Warning: &x");
        assert_eq!(colored("&2chunky&r - x"), "§2chunky§r - x");
        assert_eq!(lang.translate("missing_key", false, &[]), "missing_key");
    }
}
