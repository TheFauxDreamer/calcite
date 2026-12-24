//! The mod's two config files, `config/voicechat/voicechat-server.properties` and `translations.properties`, read and
//! written as its configbuilder library does (`CommentedProperties`, `ConfigBuilderImpl`): every entry is read, put
//! in its range or back to its default when it does not parse, written back with its comments in the order the mod
//! defines them, and unknown keys are dropped.

use std::path::{Path, PathBuf};

/// `CommonCompatibilityManager.getModName()`.
pub const MOD_NAME: &str = "Simple Voice Chat";
/// The version of Simple Voice Chat this port follows.
pub const MOD_VERSION: &str = "2.6.28+26.4.1";
const FOLDER: &str = "voicechat";
const SERVER_FILE: &str = "voicechat-server.properties";
const TRANSLATIONS_FILE: &str = "translations.properties";

/// `ServerConfig.Codec`, in its order: the secret sends its ordinal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    Voip,
    Audio,
    RestrictedLowDelay,
}

impl Codec {
    const NAMES: [(&'static str, Codec); 3] = [("VOIP", Codec::Voip), ("AUDIO", Codec::Audio), ("RESTRICTED_LOWDELAY", Codec::RestrictedLowDelay)];

    pub fn ordinal(self) -> u8 {
        self as u8
    }

    fn name(self) -> &'static str {
        Codec::NAMES[self as usize].0
    }

    fn parse(text: &str) -> Option<Codec> {
        Codec::NAMES.iter().find(|(name, _)| *name == text).map(|(_, codec)| *codec)
    }
}

/// `ServerConfig`.
#[derive(Debug, Clone, PartialEq)]
pub struct ServerConfig {
    pub port: i32,
    pub bind_address: String,
    pub max_voice_distance: f64,
    pub whisper_distance: f64,
    pub codec: Codec,
    pub mtu_size: i32,
    pub tcp_rate_limit: i32,
    pub keep_alive: i32,
    pub enable_groups: bool,
    pub voice_host: String,
    pub allow_recording: bool,
    pub spectator_interaction: bool,
    pub spectator_player_possession: bool,
    pub force_voice_chat: bool,
    pub login_timeout: i32,
    pub broadcast_range: f64,
    pub allow_pings: bool,
    pub use_natives: bool,
    pub threaded_server_support: bool,
}

/// `Translations`: the server's own texts, which a server owner may change.
#[derive(Debug, Clone, PartialEq)]
pub struct Translations {
    pub force_voicechat_kick_message: String,
    pub voicechat_not_compatible_message: String,
    pub voicechat_needed_for_command_message: String,
    pub player_command_message: String,
}

/// One entry as `ConfigBuilder` defines it: key, default, range and comments.
enum Entry {
    Integer(&'static str, i32, i32, i32, &'static [&'static str]),
    Double(&'static str, f64, f64, f64, &'static [&'static str]),
    Boolean(&'static str, bool, &'static [&'static str]),
    Text(&'static str, &'static str, &'static [&'static str]),
    Codec(&'static str, Codec, &'static [&'static str]),
}

/// A value read back from the properties.
#[derive(Debug, Clone, PartialEq)]
enum Value {
    Integer(i32),
    Double(f64),
    Boolean(bool),
    Text(String),
    Codec(Codec),
}

impl Value {
    fn integer(&self) -> i32 {
        match self {
            Value::Integer(value) => *value,
            _ => unreachable!("an integer entry"),
        }
    }

    fn double(&self) -> f64 {
        match self {
            Value::Double(value) => *value,
            _ => unreachable!("a double entry"),
        }
    }

    fn boolean(&self) -> bool {
        match self {
            Value::Boolean(value) => *value,
            _ => unreachable!("a boolean entry"),
        }
    }

    fn text(&self) -> String {
        match self {
            Value::Text(value) => value.clone(),
            _ => unreachable!("a string entry"),
        }
    }

    fn codec(&self) -> Codec {
        match self {
            Value::Codec(value) => *value,
            _ => unreachable!("a codec entry"),
        }
    }
}

const SERVER_ENTRIES: [Entry; 19] = [
    Entry::Integer(
        "port",
        24454,
        -1,
        65535,
        &[
            "The port number to use for the voice chat communication.",
            "Audio packets are always transmitted via the UDP protocol on the port number",
            "specified here, independently of other networking used for the game server.",
            "Set this to '-1' to use the same port number that is used by the Minecraft server.",
            "However, it is strongly recommended NOT to use the same port number because UDP on",
            "it is also used by default for the server query. Doing so may crash the server!",
            "This option only works on dedicated servers.",
        ],
    ),
    Entry::Text(
        "bind_address",
        "",
        &[
            "The server IP address to bind the voice chat to",
            "Leave blank to use the 'server-ip' property from the 'server.properties' config file",
            "To bind to the wildcard IP address, use '*'",
            "This option only works on dedicated servers",
        ],
    ),
    Entry::Double("max_voice_distance", 48.0, 1.0, 1_000_000.0, &["The distance to which the voice can be heard"]),
    Entry::Double("whisper_distance", 24.0, 1.0, 1_000_000.0, &["The distance to which the voice can be heard when whispering"]),
    Entry::Codec("codec", Codec::Voip, &["The Opus codec", "Valid values are 'VOIP', 'AUDIO', and 'RESTRICTED_LOWDELAY'"]),
    Entry::Integer("mtu_size", 1275, 512, 2048, &["The maximum size that audio packets are allowed to have (in bytes)", "Setting this to lower values might cause issues"]),
    Entry::Integer(
        "tcp_rate_limit",
        16,
        -1,
        1024,
        &[
            "The maximum number of packets a player can send per second",
            "Set this to -1 to disable the rate limit - This must be greater than 0 in all other cases",
            "This only applies to voice chat packets that are sent through Minecrafts networking",
            "This affects actions like opening/joining/leaving voice chat groups or general state changes like disabling/enabling the voice chat",
        ],
    ),
    Entry::Integer("keep_alive", 1000, 1000, i32::MAX, &["The frequency at which keep-alive packets are sent (in milliseconds)", "Setting this to a higher value may result in timeouts"]),
    Entry::Boolean("enable_groups", true, &["If group chats are allowed"]),
    Entry::Text(
        "voice_host",
        "",
        &[
            "The hostname that clients should use to connect to the voice chat",
            "This may also include a port, e.g. 'example.com:24454' or just a port, e.g. '24454'",
            "Do NOT change this value if you don't know what you're doing",
            "This option only works on dedicated servers",
        ],
    ),
    Entry::Boolean("allow_recording", true, &["If players are allowed to record the voice chat audio"]),
    Entry::Boolean("spectator_interaction", false, &["If spectators are allowed to talk to other players"]),
    Entry::Boolean("spectator_player_possession", false, &["If spectators can talk to players they are spectating"]),
    Entry::Boolean("force_voice_chat", false, &["If players without the voice chat mod should be kicked from the server"]),
    Entry::Integer(
        "login_timeout",
        10000,
        100,
        i32::MAX,
        &["The amount of time the server should wait to check if a player has the mod installed (in milliseconds)", "Only relevant when 'force_voice_chat' is set to 'true'"],
    ),
    Entry::Double("broadcast_range", -1.0, -1.0, f64::MAX, &["The range in which the voice chat should broadcast audio", "A value less than 0 means 'max_voice_distance'"]),
    Entry::Boolean("allow_pings", true, &["If the voice chat server should reply to external pings"]),
    Entry::Boolean("use_natives", true, &["If the mod should load native libraries on dedicated servers", "This is mostly relevant for voice chat addons"]),
    Entry::Boolean(
        "threaded_server_support",
        false,
        &[
            "If the voice chat should support servers that run multiple threads, like Folia",
            "Disabling this may slightly improve performance, but can cause issues on servers that don't run everything on a single thread",
        ],
    ),
];

const TRANSLATION_HEADER: [&str; 2] = ["Simple Voice Chat translations", "This file contains all server-side translations for the Simple Voice Chat mod"];

const TRANSLATION_ENTRIES: [Entry; 4] = [
    Entry::Text(
        "force_voicechat_kick_message",
        "You need %s %s to play on this server",
        &[
            "The message a player gets when kicked for not having voice chat installed and the server has force_voicechat enabled",
            "The first parameter is the mod/plugin name and the second parameter is the mod/plugin version",
        ],
    ),
    Entry::Text(
        "voicechat_not_compatible_message",
        "Your voice chat client version is not compatible with the server-side version.\\nPlease install version %s of %s.",
        &["The message a player gets when joining a server with an incompatible voice chat version", "The first parameter is the mod/plugin version and the second parameter is the mod/plugin name"],
    ),
    Entry::Text(
        "voicechat_needed_for_command_message",
        "You need to have %s installed on your client to use this command",
        &["The message a player gets when trying to execute a command that requires the voice chat mod installed on the client side.", "The first parameter is the mod/plugin name"],
    ),
    Entry::Text("player_command_message", "This command can only be executed as a player", &["The message a player gets when trying to execute a command that can only be executed as a player"]),
];

impl ServerConfig {
    /// Reads `config/voicechat/voicechat-server.properties` and writes it back, as `Voicechat.initializeConfigs` does.
    pub fn load(config_dir: &Path) -> ServerConfig {
        let header = format!("{MOD_NAME} server config v{MOD_VERSION}");
        let values = build(&folder(config_dir).join(SERVER_FILE), &[header.as_str()], &SERVER_ENTRIES);
        ServerConfig {
            port: values[0].integer(),
            bind_address: values[1].text(),
            max_voice_distance: values[2].double(),
            whisper_distance: values[3].double(),
            codec: values[4].codec(),
            mtu_size: values[5].integer(),
            tcp_rate_limit: values[6].integer(),
            keep_alive: values[7].integer(),
            enable_groups: values[8].boolean(),
            voice_host: values[9].text(),
            allow_recording: values[10].boolean(),
            spectator_interaction: values[11].boolean(),
            spectator_player_possession: values[12].boolean(),
            force_voice_chat: values[13].boolean(),
            login_timeout: values[14].integer(),
            broadcast_range: values[15].double(),
            allow_pings: values[16].boolean(),
            use_natives: values[17].boolean(),
            threaded_server_support: values[18].boolean(),
        }
    }
}

impl Translations {
    /// Reads `config/voicechat/translations.properties` and writes it back.
    pub fn load(config_dir: &Path) -> Translations {
        let values = build(&folder(config_dir).join(TRANSLATIONS_FILE), &TRANSLATION_HEADER, &TRANSLATION_ENTRIES);
        Translations {
            force_voicechat_kick_message: values[0].text(),
            voicechat_not_compatible_message: values[1].text(),
            voicechat_needed_for_command_message: values[2].text(),
            player_command_message: values[3].text(),
        }
    }
}

fn folder(config_dir: &Path) -> PathBuf {
    config_dir.join(FOLDER)
}

/// `ConfigBuilder.Builder.build`: load, read each entry and put it back fixed, drop unknown keys, sort by definition,
/// save.
fn build(path: &Path, header: &[&str], entries: &[Entry]) -> Vec<Value> {
    let mut properties = match std::fs::read(path) {
        Ok(bytes) => CommentedProperties::load(&String::from_utf8_lossy(&bytes)).unwrap_or_else(|| {
            eprintln!("SEVERE: Failed to reload config");
            CommentedProperties::default()
        }),
        Err(_) => CommentedProperties::default(),
    };
    properties.header = header.iter().map(|line| (*line).to_owned()).collect();
    let values: Vec<Value> = entries.iter().map(|entry| entry.reload(&mut properties)).collect();
    properties.properties.retain(|(key, _)| entries.iter().any(|entry| entry.key() == key));
    properties.properties.sort_by_key(|(key, _)| entries.iter().position(|entry| entry.key() == key));
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, properties.save());
    values
}

impl Entry {
    fn key(&self) -> &'static str {
        match self {
            Entry::Integer(key, ..) | Entry::Double(key, ..) | Entry::Boolean(key, ..) | Entry::Text(key, ..) | Entry::Codec(key, ..) => key,
        }
    }

    fn comments(&self) -> &'static [&'static str] {
        match self {
            Entry::Integer(.., comments) | Entry::Double(.., comments) | Entry::Boolean(.., comments) | Entry::Text(.., comments) | Entry::Codec(.., comments) => comments,
        }
    }

    /// `AbstractConfigEntry.reload`: the stored value parsed and fixed, else the default; either way written back with
    /// the entry's comments.
    fn reload(&self, properties: &mut CommentedProperties) -> Value {
        let stored = properties.get(self.key());
        let value = match self {
            Entry::Integer(_, default, min, max, _) => Value::Integer(stored.and_then(calcite_java::parse_decimal_int).map_or(*default, |value| value.min(*max).max(*min))),
            Entry::Double(_, default, min, max, _) => Value::Double(stored.and_then(parse_double).map_or(*default, |value| java_clamp(value, *min, *max))),
            Entry::Boolean(_, default, _) => Value::Boolean(stored.map_or(*default, |text| text.eq_ignore_ascii_case("true"))),
            Entry::Text(_, default, _) => Value::Text(stored.unwrap_or(default).to_owned()),
            Entry::Codec(_, default, _) => Value::Codec(stored.and_then(Codec::parse).unwrap_or(*default)),
        };
        let serialized = match &value {
            Value::Integer(value) => value.to_string(),
            Value::Double(value) => calcite_java::double_to_string(*value),
            Value::Boolean(value) => value.to_string(),
            Value::Text(value) => value.clone(),
            Value::Codec(codec) => codec.name().to_owned(),
        };
        properties.set(self.key(), serialized, self.comments());
        value
    }
}

/// `Math.max(Math.min(value, max), min)`, where NaN stays NaN.
fn java_clamp(value: f64, min: f64, max: f64) -> f64 {
    if value.is_nan() { value } else { value.min(max).max(min) }
}

/// `Double.parseDouble`: Java trims control characters and spaces, takes `NaN` and `Infinity` with a sign, and a float
/// or double suffix.
fn parse_double(text: &str) -> Option<f64> {
    let trimmed = text.trim_matches(|character: char| character <= ' ');
    let (negative, unsigned) = match trimmed.as_bytes().first()? {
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

/// `CommentedProperties` with `strict` off: header comments, then each key with its comments, in order.
#[derive(Debug, Default)]
struct CommentedProperties {
    header: Vec<String>,
    properties: Vec<(String, (Vec<String>, String))>,
}

impl CommentedProperties {
    fn get(&self, key: &str) -> Option<&str> {
        self.properties.iter().find(|(known, _)| known == key).map(|(_, (_, value))| value.as_str())
    }

    /// `set`: a new key goes last, a known one keeps its place.
    fn set(&mut self, key: &str, value: String, comments: &[&str]) {
        let comments = comments.iter().map(|comment| (*comment).to_owned()).collect();
        match self.properties.iter_mut().find(|(known, _)| known == key) {
            Some((_, property)) => *property = (comments, value),
            None => self.properties.push((key.to_owned(), (comments, value))),
        }
    }

    /// `load`: comments before the first blank line are the header, others belong to the key after them. `None` for a
    /// malformed `\u` escape, which Java throws on.
    fn load(text: &str) -> Option<CommentedProperties> {
        let mut loaded = CommentedProperties::default();
        let mut header = true;
        let mut previous: Vec<String> = Vec::new();
        for line in logical_lines(text) {
            if line.chars().all(|character| character <= ' ') {
                if header {
                    loaded.header.append(&mut previous);
                    header = false;
                }
                continue;
            }
            let (key, value) = read_line(&line)?;
            match key {
                None => previous.push(value),
                Some(key) => {
                    let property = (std::mem::take(&mut previous), value);
                    match loaded.properties.iter_mut().find(|(known, _)| *known == key) {
                        Some((_, known)) => *known = property,
                        None => loaded.properties.push((key, property)),
                    }
                    header = false;
                }
            }
        }
        Some(loaded)
    }

    /// `save`, as a `PrintWriter` prints it.
    fn save(&self) -> String {
        let mut out = String::new();
        for comment in split_lines(&self.header) {
            out.push_str("# ");
            out.push_str(&comment);
            out.push('\n');
        }
        if !self.header.is_empty() {
            out.push('\n');
        }
        for (key, (comments, value)) in &self.properties {
            for comment in split_lines(comments) {
                out.push_str("# ");
                out.push_str(&comment);
                out.push('\n');
            }
            out.push_str(&escape_key(key));
            out.push('=');
            out.push_str(&escape_value(value));
            out.push('\n');
        }
        out
    }
}

/// `removeNewLines`: comments split at line breaks, as `split("\\r?\\n")` does, which drops empty parts at the end.
fn split_lines(comments: &[String]) -> Vec<String> {
    let mut lines = Vec::new();
    for comment in comments {
        if !comment.contains('\n') {
            lines.push(comment.clone());
            continue;
        }
        let pieces: Vec<&str> = comment.split('\n').collect();
        let last = pieces.len() - 1;
        let mut parts: Vec<String> = pieces
            .iter()
            .enumerate()
            .map(|(index, part)| if index < last { part.strip_suffix('\r').unwrap_or(part) } else { part })
            .map(str::to_owned)
            .collect();
        while parts.last().is_some_and(String::is_empty) {
            parts.pop();
        }
        lines.extend(parts);
    }
    lines
}

/// `LineReader.nextLine`: a line ending in a backslash continues on the next one.
fn logical_lines(text: &str) -> Vec<String> {
    let mut physical: Vec<&str> = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        match rest.find(['\n', '\r']) {
            Some(end) => {
                physical.push(&rest[..end]);
                let skip = if rest[end..].starts_with("\r\n") { 2 } else { 1 };
                rest = &rest[end + skip..];
            }
            None => {
                physical.push(rest);
                rest = "";
            }
        }
    }
    let mut lines = Vec::new();
    let mut index = 0;
    while index < physical.len() {
        let mut line = String::new();
        loop {
            let part = physical[index];
            index += 1;
            match part.strip_suffix('\\') {
                Some(continued) if index < physical.len() => line.push_str(continued),
                Some(continued) => {
                    line.push_str(continued);
                    break;
                }
                None => {
                    line.push_str(part);
                    break;
                }
            }
        }
        lines.push(line);
    }
    lines
}

/// `CommentedProperties.readLine`: a key and value, or a comment (`None` as the key).
fn read_line(line: &str) -> Option<(Option<String>, String)> {
    let mut key = String::new();
    let mut value = String::new();
    let mut is_key = true;
    let mut is_comment = false;
    let mut preceding_backslash = false;
    let mut only_whitespace = true;
    let mut start_of_value = false;
    let mut characters = line.chars();
    while let Some(character) = characters.next() {
        let whitespace = is_whitespace(character);
        if is_comment {
            if !only_whitespace || !whitespace {
                only_whitespace = false;
                value.push(character);
            }
        } else if preceding_backslash {
            let escaped = escaped_character(character, &mut characters)?;
            if is_key {
                key.push(escaped);
            } else {
                value.push(escaped);
            }
            preceding_backslash = false;
            start_of_value = false;
        } else if character == '\\' {
            preceding_backslash = true;
        } else if (character == '#' || character == '!') && only_whitespace {
            is_comment = true;
        } else {
            if is_key {
                if key.is_empty() && whitespace {
                    continue;
                }
                if is_separator(character) {
                    is_key = false;
                    start_of_value = true;
                    only_whitespace = false;
                    continue;
                }
                if whitespace {
                    continue;
                }
                key.push(character);
            } else {
                if start_of_value && (whitespace || is_separator(character)) {
                    continue;
                }
                value.push(character);
                start_of_value = false;
            }
            if only_whitespace && !whitespace {
                only_whitespace = false;
            }
        }
    }
    Some((if is_comment { None } else { Some(key) }, value))
}

/// `readEscapedCharacter`: `\t`, `\r`, `\n`, `\f`, `\uXXXX`, or the character itself.
fn escaped_character(character: char, rest: &mut std::str::Chars) -> Option<char> {
    Some(match character {
        't' => '\t',
        'r' => '\r',
        'n' => '\n',
        'f' => '\u{c}',
        'u' => {
            let mut unit: u32 = 0;
            for _ in 0..4 {
                unit = (unit << 4) + rest.next()?.to_digit(16)?;
            }
            char::from_u32(unit).unwrap_or(char::REPLACEMENT_CHARACTER)
        }
        other => other,
    })
}

/// `Character.isWhitespace`, with the separators `isWhitespace` in `CommentedProperties` adds.
fn is_whitespace(character: char) -> bool {
    matches!(character, ' ' | '\t' | '\r' | '\u{c}' | '\n' | '\u{b}' | '\u{1c}'..='\u{1f}')
        || (character.is_whitespace() && !matches!(character, '\u{a0}' | '\u{2007}' | '\u{202f}' | '\u{85}'))
}

fn is_separator(character: char) -> bool {
    matches!(character, '=' | ':' | ' ' | '\t' | '\u{c}')
}

/// `escape`: backslashes, line breaks, tabs, `#` and `!` escaped, and everything past ASCII as `\uXXXX`.
fn escape(text: &str) -> String {
    let replaced = text.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "\\n").replace('\t', "\\t").replace('#', "\\#").replace('!', "\\!");
    let mut escaped = String::with_capacity(replaced.len());
    for unit in replaced.encode_utf16() {
        if unit < 0x80 {
            escaped.push(char::from(unit as u8));
        } else {
            escaped.push_str(&format!("\\u{unit:04X}"));
        }
    }
    escaped
}

fn escape_key(key: &str) -> String {
    escape(key).replace(' ', "\\ ").replace('=', "\\=").replace(':', "\\:")
}

fn escape_value(value: &str) -> String {
    let escaped = escape(value);
    if escaped.starts_with(' ') { format!("\\{escaped}") } else { escaped }
}

/// `String.formatted` for the translations: `%s` takes the next argument, `%n$s` the n-th, `%%` and `%n` are a percent
/// sign and a line break.
pub fn format(template: &str, arguments: &[&str]) -> String {
    let mut out = String::new();
    let mut next = 0;
    let mut characters = template.chars().peekable();
    while let Some(character) = characters.next() {
        if character != '%' {
            out.push(character);
            continue;
        }
        let mut index = String::new();
        while let Some(digit) = characters.peek().copied().filter(char::is_ascii_digit) {
            index.push(digit);
            characters.next();
        }
        if !index.is_empty() && characters.peek() == Some(&'$') {
            characters.next();
            if characters.peek() == Some(&'s') {
                characters.next();
                let position: usize = index.parse().unwrap_or(0);
                out.push_str(arguments.get(position.wrapping_sub(1)).copied().unwrap_or("null"));
                continue;
            }
            out.push('%');
            out.push_str(&index);
            out.push('$');
            continue;
        }
        if !index.is_empty() {
            out.push('%');
            out.push_str(&index);
            continue;
        }
        match characters.peek() {
            Some('s') => {
                characters.next();
                out.push_str(arguments.get(next).copied().unwrap_or("null"));
                next += 1;
            }
            Some('%') => {
                characters.next();
                out.push('%');
            }
            Some('n') => {
                characters.next();
                out.push('\n');
            }
            _ => out.push('%'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SERVER_DEFAULTS: &str = include_str!("../testdata/voicechat-server.properties");
    const TRANSLATION_DEFAULTS: &str = include_str!("../testdata/translations.properties");

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("calcite-voice-chat-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn defaults_are_written_as_the_mod_writes_them() {
        let dir = scratch("defaults");
        let config = ServerConfig::load(&dir);
        let translations = Translations::load(&dir);
        assert_eq!(std::fs::read_to_string(dir.join("voicechat").join(SERVER_FILE)).unwrap(), SERVER_DEFAULTS);
        assert_eq!(std::fs::read_to_string(dir.join("voicechat").join(TRANSLATIONS_FILE)).unwrap(), TRANSLATION_DEFAULTS);
        assert_eq!(config.port, 24454);
        assert_eq!(config.codec, Codec::Voip);
        assert_eq!(translations.voicechat_not_compatible_message, "Your voice chat client version is not compatible with the server-side version.\\nPlease install version %s of %s.");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn values_are_fixed_and_unknown_keys_dropped() {
        let dir = scratch("fixed");
        std::fs::create_dir_all(dir.join("voicechat")).unwrap();
        std::fs::write(
            dir.join("voicechat").join(SERVER_FILE),
            "# old header\n\nunknown=1\nport=99999\nmax_voice_distance = 0.5\ncodec=audio\nenable_groups=TRUE\nvoice_host=  host:1\\\n234\nkeep_alive=abc\n",
        )
        .unwrap();
        let config = ServerConfig::load(&dir);
        assert_eq!(config.port, 65535);
        assert_eq!(config.max_voice_distance, 1.0);
        assert_eq!(config.codec, Codec::Voip);
        assert!(config.enable_groups);
        assert_eq!(config.voice_host, "host:1234");
        assert_eq!(config.keep_alive, 1000);
        let written = std::fs::read_to_string(dir.join("voicechat").join(SERVER_FILE)).unwrap();
        assert!(written.starts_with("# Simple Voice Chat server config v2.6.28+26.4.1\n\n# The port number"));
        assert!(!written.contains("unknown"));
        assert!(written.contains("\nport=65535\n"));
        assert!(written.contains("\nvoice_host=host:1234\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn values_are_escaped() {
        assert_eq!(escape_value(" a#b!c\\d\u{e9}"), "\\ a\\#b\\!c\\\\d\\u00E9");
        assert_eq!(read_line("key = \\ value\\u00e9").unwrap(), (Some("key".to_owned()), " value\u{e9}".to_owned()));
        assert_eq!(read_line("  # a comment").unwrap(), (None, "a comment".to_owned()));
    }

    #[test]
    fn translations_format_like_java() {
        assert_eq!(format("You need %s %s to play", &["A", "B"]), "You need A B to play");
        assert_eq!(format("%2$s then %1$s, 100%%", &["one", "two"]), "two then one, 100%");
    }
}
