//! `config/copper_rails.properties`, read and written as the original's `CopperRailsConfig` does.

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::SystemTime;

use calcite_mod_api::LogLevel;

pub const FILE: &str = "copper_rails.properties";
pub const MIN_SPEED: f64 = 0.25;
pub const MAX_SPEED: f64 = 3.5;
const DEFAULT_SPEED: f64 = 2.0;

/// The settings, shared between the commands and the hooks that run inside the minecart tick.
#[derive(Debug)]
pub struct Settings {
    rail: AtomicU64,
    powered: AtomicU64,
    corner_momentum: AtomicBool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            rail: AtomicU64::new(DEFAULT_SPEED.to_bits()),
            powered: AtomicU64::new(DEFAULT_SPEED.to_bits()),
            corner_momentum: AtomicBool::new(true),
        }
    }
}

impl Settings {
    pub fn rail(&self) -> f64 {
        f64::from_bits(self.rail.load(Ordering::Relaxed))
    }

    pub fn powered(&self) -> f64 {
        f64::from_bits(self.powered.load(Ordering::Relaxed))
    }

    pub fn corner_momentum(&self) -> bool {
        self.corner_momentum.load(Ordering::Relaxed)
    }

    pub fn set_rail(&self, speed: f64) {
        self.rail.store(clamp(speed).to_bits(), Ordering::Relaxed);
    }

    pub fn set_powered(&self, speed: f64) {
        self.powered.store(clamp(speed).to_bits(), Ordering::Relaxed);
    }

    pub fn set_corner_momentum(&self, on: bool) {
        self.corner_momentum.store(on, Ordering::Relaxed);
    }

    /// The faster of the two multipliers.
    pub fn max_multiplier(&self) -> f64 {
        self.rail().max(self.powered())
    }
}

fn clamp(speed: f64) -> f64 {
    speed.clamp(MIN_SPEED, MAX_SPEED)
}

/// A line for the server log, at the level the original logs it.
pub type Note = (LogLevel, String);

/// `CopperRailsConfig.load`: reads the file, or writes it with the current settings when it does not exist. Returns
/// the file's modification time, and what to log.
pub fn load(settings: &Settings, path: &Path) -> (Option<SystemTime>, Vec<Note>) {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return save(settings, path),
        Err(error) => return (None, vec![(LogLevel::Error, format!("[Copper Rails] Could not read {}, using defaults\n{error}", path.display()))]),
    };
    let mut notes = Vec::new();
    let property = |key: &str| properties(&text).find(|(found, _)| *found == key).map(|(_, value)| value);
    settings.set_rail(parse_speed(property("copper_rail_speed"), &mut notes));
    settings.set_powered(parse_speed(property("copper_powered_rail_speed"), &mut notes));
    settings.set_corner_momentum(property("corner_momentum").is_none_or(|value| value.trim().eq_ignore_ascii_case("true")));
    (modified(path), notes)
}

fn parse_speed(value: Option<&str>, notes: &mut Vec<Note>) -> f64 {
    let Some(value) = value else {
        return DEFAULT_SPEED;
    };
    match value.trim().parse::<f64>() {
        Ok(speed) if !speed.is_nan() => clamp(speed),
        _ => {
            notes.push((LogLevel::Warn, format!("[Copper Rails] '{value}' is not a number, using {}", java_double(DEFAULT_SPEED))));
            DEFAULT_SPEED
        }
    }
}

/// The `key=value` pairs of a Java properties file: `#` and `!` start comments, and `=`, `:` or whitespace end a key.
fn properties(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.lines().map(str::trim_start).filter(|line| !line.is_empty() && !line.starts_with('#') && !line.starts_with('!')).map(|line| {
        let end = line.find(['=', ':', ' ', '\t']).unwrap_or(line.len());
        let (key, rest) = line.split_at(end);
        let rest = rest.trim_start();
        let rest = rest.strip_prefix(['=', ':']).unwrap_or(rest).trim_start();
        (key, rest)
    })
}

/// `CopperRailsConfig.save`: writes the file with its comments and the current settings.
pub fn save(settings: &Settings, path: &Path) -> (Option<SystemTime>, Vec<Note>) {
    let text = format!(
        "# Copper Rails settings\n# Change these in game with /copperrails (server operators), or edit this file.\n# Saved edits apply within about 2 seconds, no restart needed.\n# Only the SERVER's copy of this file matters in multiplayer.\n#\n# Speed multipliers compared to normal rails (vanilla top speed = 8 blocks/second):\n#   1.0 = vanilla, 2.0 = twice as fast (16 b/s), 2.5 = 20 b/s, 3.0 = 24 b/s\n# Allowed range: 0.25 to 3.5 (Minecraft's minecart physics can't go faster).\ncopper_rail_speed={}\ncopper_powered_rail_speed={}\n\n# true  = carts coming off copper track keep their speed through curves\n#         (any curve, normal or copper), up to 18 blocks/second.\n# false = carts slow to vanilla speed before every curve.\ncorner_momentum={}\n",
        java_double(settings.rail()),
        java_double(settings.powered()),
        settings.corner_momentum()
    );
    let written = path.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::write(path, text));
    match written {
        Ok(()) => (modified(path), Vec::new()),
        Err(error) => (None, vec![(LogLevel::Error, format!("[Copper Rails] Could not save {}\n{error}", path.display()))]),
    }
}

pub fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|metadata| metadata.modified()).ok()
}

/// A double as Java's `String.valueOf` writes the ones in the allowed range: `2.0`, not `2`.
pub fn java_double(value: f64) -> String {
    format!("{value:?}")
}

/// `String.format("%.Nf", value)`: rounds half up on the value's exact decimal digits, as Java's `Formatter` does.
pub fn java_fixed(value: f64, places: usize) -> String {
    let exact = format!("{:.80}", value.abs());
    let (whole, fraction) = exact.split_once('.').expect("fixed notation has a point");
    let mut digits: Vec<u8> = whole.bytes().chain(fraction.bytes().take(places)).collect();
    if fraction.as_bytes()[places] >= b'5' {
        let mut index = digits.len();
        loop {
            if index == 0 {
                digits.insert(0, b'1');
                break;
            }
            index -= 1;
            if digits[index] == b'9' {
                digits[index] = b'0';
            } else {
                digits[index] += 1;
                break;
            }
        }
    }
    let split = digits.len() - places;
    let mut text = String::from_utf8(digits[..split].to_vec()).expect("digits are ASCII");
    if places > 0 {
        text.push('.');
        text.push_str(std::str::from_utf8(&digits[split..]).expect("digits are ASCII"));
    }
    if value.is_sign_negative() && text.bytes().any(|digit| digit.is_ascii_digit() && digit != b'0') {
        text.insert(0, '-');
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_like_java() {
        assert_eq!(java_double(2.0), "2.0");
        assert_eq!(java_double(2.5), "2.5");
        assert_eq!(java_double(0.25), "0.25");
        assert_eq!(java_fixed(2.0, 2), "2.00");
        assert_eq!(java_fixed(2.125, 2), "2.13");
        assert_eq!(java_fixed(17.0, 1), "17.0");
        assert_eq!(java_fixed(0.25 * 8.0, 1), "2.0");
        assert_eq!(java_fixed(9.96, 1), "10.0");
        assert_eq!(java_fixed(3.5, 2), "3.50");
    }

    #[test]
    fn reads_properties() {
        let settings = Settings::default();
        let dir = std::env::temp_dir().join(format!("copper-rails-settings-{}", std::process::id()));
        let path = dir.join(FILE);
        let (_, notes) = load(&settings, &path);
        assert!(notes.is_empty());
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("copper_rail_speed=2.0\ncopper_powered_rail_speed=2.0\n"));
        assert!(text.ends_with("corner_momentum=true\n"));
        fs::write(&path, "# edited\ncopper_rail_speed = 9\ncopper_powered_rail_speed:fast\ncorner_momentum=FALSE\n").unwrap();
        let (_, notes) = load(&settings, &path);
        assert_eq!(settings.rail(), MAX_SPEED);
        assert_eq!(settings.powered(), DEFAULT_SPEED);
        assert!(!settings.corner_momentum());
        assert_eq!(notes, vec![(LogLevel::Warn, "[Copper Rails] 'fast' is not a number, using 2.0".to_owned())]);
        fs::remove_dir_all(dir).unwrap();
    }
}
