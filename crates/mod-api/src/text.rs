use std::fmt;

use serde_json::{Map, Value};

/// A chat component, the same JSON that `/tellraw` takes.
///
/// ```
/// use calcite_mod_api::{Color, Text};
/// let text = Text::literal("Home set").color(Color::Green).append(Text::literal(" (spawn)").color(Color::Gray));
/// assert_eq!(text.plain(), "Home set (spawn)");
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Text(Map<String, Value>);

/// The JSON keys that mark [`Text::int`] and [`Text::long`].
pub const INT_ARGUMENT: &str = "calcite:int";
pub const LONG_ARGUMENT: &str = "calcite:long";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Color {
    Black,
    DarkBlue,
    DarkGreen,
    DarkAqua,
    DarkRed,
    DarkPurple,
    Gold,
    Gray,
    DarkGray,
    Blue,
    Green,
    Aqua,
    Red,
    LightPurple,
    Yellow,
    White,
}

impl Color {
    pub fn name(self) -> &'static str {
        match self {
            Color::Black => "black",
            Color::DarkBlue => "dark_blue",
            Color::DarkGreen => "dark_green",
            Color::DarkAqua => "dark_aqua",
            Color::DarkRed => "dark_red",
            Color::DarkPurple => "dark_purple",
            Color::Gold => "gold",
            Color::Gray => "gray",
            Color::DarkGray => "dark_gray",
            Color::Blue => "blue",
            Color::Green => "green",
            Color::Aqua => "aqua",
            Color::Red => "red",
            Color::LightPurple => "light_purple",
            Color::Yellow => "yellow",
            Color::White => "white",
        }
    }
}

impl Text {
    pub fn literal(text: impl Into<String>) -> Text {
        let mut map = Map::new();
        map.insert("text".to_owned(), Value::String(text.into()));
        Text(map)
    }

    /// A translated text, shown in each player's own language, such as `multiplayer.player.joined`.
    pub fn translatable(key: impl Into<String>, with: Vec<Text>) -> Text {
        let mut map = Map::new();
        map.insert("translate".to_owned(), Value::String(key.into()));
        if !with.is_empty() {
            map.insert("with".to_owned(), Value::Array(with.into_iter().map(Text::into_json).collect()));
        }
        Text(map)
    }

    /// A Java `int` as an argument of a translatable text, as `Component.translatable(key, 5)` passes it: sent as a
    /// number rather than as text. It only means something among [`translatable`](Self::translatable)'s arguments.
    pub fn int(value: i32) -> Text {
        let mut map = Map::new();
        map.insert(INT_ARGUMENT.to_owned(), Value::from(value));
        Text(map)
    }

    /// A Java `long` as an argument of a translatable text, as `Component.translatable(key, 5L)` passes it.
    pub fn long(value: i64) -> Text {
        let mut map = Map::new();
        map.insert(LONG_ARGUMENT.to_owned(), Value::from(value));
        Text(map)
    }

    /// A component from its JSON form. A bare string becomes a literal text; anything that is not an object or a string is
    /// refused.
    pub fn from_json(json: Value) -> Option<Text> {
        match json {
            Value::Object(map) => Some(Text(map)),
            Value::String(text) => Some(Text::literal(text)),
            _ => None,
        }
    }

    /// The text a client shows for a translatable text whose key it does not know (`translatableWithFallback`).
    pub fn fallback(self, fallback: impl Into<String>) -> Text {
        self.with("fallback", Value::String(fallback.into()))
    }

    pub fn color(self, color: Color) -> Text {
        self.with("color", Value::String(color.name().to_owned()))
    }

    /// A color as `#rrggbb`.
    pub fn hex_color(self, rgb: u32) -> Text {
        self.with("color", Value::String(format!("#{:06x}", rgb & 0xff_ffff)))
    }

    pub fn bold(self) -> Text {
        self.with("bold", Value::Bool(true))
    }

    pub fn italic(self) -> Text {
        self.with("italic", Value::Bool(true))
    }

    pub fn underlined(self) -> Text {
        self.with("underlined", Value::Bool(true))
    }

    /// Runs a command when the player clicks the text. Vanilla clients ask first when the command needs more than the
    /// player's permission.
    pub fn run_command(self, command: impl Into<String>) -> Text {
        self.click_event("run_command", "command", command.into())
    }

    /// Puts a command in the player's chat box when they click the text.
    pub fn suggest_command(self, command: impl Into<String>) -> Text {
        self.click_event("suggest_command", "command", command.into())
    }

    pub fn hover(self, text: Text) -> Text {
        let mut event = Map::new();
        event.insert("action".to_owned(), Value::String("show_text".to_owned()));
        event.insert("value".to_owned(), text.into_json());
        self.with("hover_event", Value::Object(event))
    }

    pub fn append(mut self, child: Text) -> Text {
        let extra = self.0.entry("extra".to_owned()).or_insert_with(|| Value::Array(Vec::new()));
        if let Value::Array(children) = extra {
            children.push(child.into_json());
        }
        self
    }

    pub fn json(&self) -> &Map<String, Value> {
        &self.0
    }

    pub fn into_json(self) -> Value {
        Value::Object(self.0)
    }

    /// The text without its styling, as the server log shows it. Translated parts show as their key.
    pub fn plain(&self) -> String {
        let mut out = String::new();
        plain_into(&self.0, &mut out);
        out
    }

    fn with(mut self, key: &str, value: Value) -> Text {
        self.0.insert(key.to_owned(), value);
        self
    }

    fn click_event(self, action: &str, field: &str, value: String) -> Text {
        let mut event = Map::new();
        event.insert("action".to_owned(), Value::String(action.to_owned()));
        event.insert(field.to_owned(), Value::String(value));
        self.with("click_event", Value::Object(event))
    }
}

fn plain_into(map: &Map<String, Value>, out: &mut String) {
    if let Some(Value::Number(number)) = map.get(INT_ARGUMENT).or_else(|| map.get(LONG_ARGUMENT)) {
        out.push_str(&number.to_string());
    } else if let Some(Value::String(text)) = map.get("text") {
        out.push_str(text);
    } else if let Some(Value::String(key)) = map.get("translate") {
        out.push_str(key);
    }
    if let Some(Value::Array(children)) = map.get("extra") {
        for child in children {
            match child {
                Value::Object(child) => plain_into(child, out),
                Value::String(text) => out.push_str(text),
                _ => {}
            }
        }
    }
}

impl From<&str> for Text {
    fn from(text: &str) -> Text {
        Text::literal(text)
    }
}

impl From<String> for Text {
    fn from(text: String) -> Text {
        Text::literal(text)
    }
}

impl fmt::Display for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.plain())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_tellraw_json() {
        let text = Text::literal("a").color(Color::Gold).bold().append(Text::literal("b").run_command("/home"));
        assert_eq!(
            text.into_json(),
            serde_json::json!({"text": "a", "color": "gold", "bold": true, "extra": [{"text": "b", "click_event": {"action": "run_command", "command": "/home"}}]})
        );
    }

    #[test]
    fn plain_text_follows_children() {
        let text = Text::translatable("commands.home", vec![]).append(Text::literal(" x"));
        assert_eq!(text.plain(), "commands.home x");
        assert_eq!(Text::from_json(serde_json::json!("hi")), Some(Text::literal("hi")));
        assert_eq!(Text::from_json(serde_json::json!(3)), None);
    }
}
