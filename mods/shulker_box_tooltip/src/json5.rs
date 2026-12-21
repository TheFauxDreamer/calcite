//! Reads JSON5 as Jankson does for the original's config file: comments (`//` and `/* */`), unquoted or single-quoted
//! keys and strings, and trailing commas.

use serde_json::{Map, Number, Value};

pub fn parse(text: &str) -> Result<Value, String> {
    let mut parser = Parser { chars: text.chars().collect(), at: 0 };
    let value = parser.value()?;
    parser.skip();
    if parser.at < parser.chars.len() {
        return Err(format!("unexpected text at character {}", parser.at));
    }
    Ok(value)
}

struct Parser {
    chars: Vec<char>,
    at: usize,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    /// Skips whitespace and comments.
    fn skip(&mut self) {
        loop {
            match (self.peek(), self.chars.get(self.at + 1)) {
                (Some(c), _) if c.is_whitespace() => self.at += 1,
                (Some('/'), Some('/')) => {
                    while self.peek().is_some_and(|c| c != '\n') {
                        self.at += 1;
                    }
                }
                (Some('/'), Some('*')) => {
                    self.at += 2;
                    while self.at < self.chars.len() && !(self.chars[self.at] == '*' && self.chars.get(self.at + 1) == Some(&'/')) {
                        self.at += 1;
                    }
                    self.at = (self.at + 2).min(self.chars.len());
                }
                _ => return,
            }
        }
    }

    fn value(&mut self) -> Result<Value, String> {
        self.skip();
        match self.peek() {
            Some('{') => self.object(),
            Some('[') => self.array(),
            Some(quote @ ('"' | '\'')) => self.string(quote).map(Value::String),
            Some(_) => self.bare(),
            None => Err("unexpected end of text".to_owned()),
        }
    }

    fn object(&mut self) -> Result<Value, String> {
        self.at += 1;
        let mut map = Map::new();
        loop {
            self.skip();
            match self.peek() {
                Some('}') => {
                    self.at += 1;
                    return Ok(Value::Object(map));
                }
                Some(',') => self.at += 1,
                Some(quote @ ('"' | '\'')) => {
                    let key = self.string(quote)?;
                    self.colon()?;
                    map.insert(key, self.value()?);
                }
                Some(_) => {
                    let start = self.at;
                    while self.peek().is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '$' || c == '-') {
                        self.at += 1;
                    }
                    if start == self.at {
                        return Err(format!("expected a key at character {start}"));
                    }
                    let key: String = self.chars[start..self.at].iter().collect();
                    self.colon()?;
                    map.insert(key, self.value()?);
                }
                None => return Err("an object is not closed".to_owned()),
            }
        }
    }

    fn colon(&mut self) -> Result<(), String> {
        self.skip();
        if self.peek() != Some(':') {
            return Err(format!("expected ':' at character {}", self.at));
        }
        self.at += 1;
        Ok(())
    }

    fn array(&mut self) -> Result<Value, String> {
        self.at += 1;
        let mut items = Vec::new();
        loop {
            self.skip();
            match self.peek() {
                Some(']') => {
                    self.at += 1;
                    return Ok(Value::Array(items));
                }
                Some(',') => self.at += 1,
                Some(_) => items.push(self.value()?),
                None => return Err("an array is not closed".to_owned()),
            }
        }
    }

    fn string(&mut self, quote: char) -> Result<String, String> {
        self.at += 1;
        let mut out = String::new();
        loop {
            let Some(c) = self.peek() else {
                return Err("a string is not closed".to_owned());
            };
            self.at += 1;
            match c {
                c if c == quote => return Ok(out),
                '\\' => {
                    let Some(escaped) = self.peek() else {
                        return Err("a string is not closed".to_owned());
                    };
                    self.at += 1;
                    match escaped {
                        'n' => out.push('\n'),
                        't' => out.push('\t'),
                        'r' => out.push('\r'),
                        'b' => out.push('\u{8}'),
                        'f' => out.push('\u{c}'),
                        'u' => {
                            let digits: String = self.chars.get(self.at..self.at + 4).unwrap_or_default().iter().collect();
                            let code = u32::from_str_radix(&digits, 16).map_err(|_| "a bad \\u escape".to_owned())?;
                            out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                            self.at += 4;
                        }
                        other => out.push(other),
                    }
                }
                c => out.push(c),
            }
        }
    }

    /// `true`, `false`, `null` or a number.
    fn bare(&mut self) -> Result<Value, String> {
        let start = self.at;
        while self.peek().is_some_and(|c| !c.is_whitespace() && !matches!(c, ',' | '}' | ']' | '/')) {
            self.at += 1;
        }
        let word: String = self.chars[start..self.at].iter().collect();
        match word.as_str() {
            "true" => Ok(Value::Bool(true)),
            "false" => Ok(Value::Bool(false)),
            "null" => Ok(Value::Null),
            _ => {
                if let Ok(whole) = word.parse::<i64>() {
                    return Ok(Value::Number(Number::from(whole)));
                }
                word.parse::<f64>()
                    .ok()
                    .and_then(Number::from_f64)
                    .map(Value::Number)
                    .ok_or_else(|| format!("unexpected {word:?} at character {start}"))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_comments_bare_keys_and_trailing_commas() {
        let value = parse("{ /* a */ \"a\": true, // b\n b: 'x', c: [1, 2,], }").unwrap();
        assert_eq!(value, serde_json::json!({"a": true, "b": "x", "c": [1, 2]}));
    }
}
