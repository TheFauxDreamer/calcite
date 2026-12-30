//! `config/playertimelimit.toml`.

use std::path::Path;

use calcite_mod_api::BossBarColor;
use jiff::civil::{Time, Weekday};
use jiff::tz::TimeZone;
use serde::Deserialize;

pub const FILE: &str = "playertimelimit.toml";
/// The file as it is first written, which also says what a setting left out of it is.
const DEFAULT: &str = include_str!("default.toml");
const SYSTEM_ZONE: &str = "system";
const HOURS_PER_DAY: f64 = 24.0;
const MILLIS_PER_HOUR: f64 = 3_600_000.0;
const MILLIS_PER_MINUTE: f64 = 60_000.0;

/// The settings, checked and ready to use.
#[derive(Debug, Clone)]
pub struct Settings {
    /// Milliseconds a day, Monday first; `None` is no limit.
    limits: [Option<i64>; 7],
    pub reset: Time,
    pub zone: TimeZone,
    /// The bar shows once this many milliseconds are left.
    pub bar_from: i64,
    pub bar_color: BossBarColor,
    pub bar_message: String,
    pub messages: Messages,
    pub afk: Afk,
    /// Milliseconds left and the message, the most time first.
    pub warnings: Vec<(i64, String)>,
}

/// Disconnecting players who do nothing, whose time would run out for nothing.
#[derive(Debug, Clone)]
pub struct Afk {
    /// Milliseconds without doing anything, or `None` to let them stand.
    pub after: Option<i64>,
    /// The warning comes this many milliseconds earlier; 0 is no warning.
    pub warn_before: i64,
    pub warning: String,
    pub message: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Messages {
    pub welcome: String,
    pub time_expired: String,
    pub time_added: String,
    pub time_removed: String,
    pub time_reset: String,
    pub paused: String,
    pub resumed: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    daily_time: DailyTime,
    reset: Reset,
    bossbar: Bar,
    afk: AfkTable,
    messages: Messages,
    warnings: Vec<Warning>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DailyTime {
    monday: f64,
    tuesday: f64,
    wednesday: f64,
    thursday: f64,
    friday: f64,
    saturday: f64,
    sunday: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reset {
    time: String,
    timezone: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Bar {
    show_last_minutes: f64,
    color: String,
    message: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AfkTable {
    minutes: f64,
    warn_minutes_before: f64,
    warning: String,
    message: String,
}

impl AfkTable {
    fn check(self) -> Result<Afk, String> {
        let after = Some(minutes("afk minutes", self.minutes)?).filter(|after| *after > 0);
        let warn_before = minutes("warn_minutes_before", self.warn_minutes_before)?;
        // There is no moment to warn at when it is as long as the wait itself.
        let warn_before = if after.is_some_and(|after| warn_before < after) { warn_before } else { 0 };
        Ok(Afk { after, warn_before, warning: self.warning, message: self.message })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Warning {
    minutes: f64,
    message: String,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings::parse("").expect("the default settings are valid")
    }
}

impl Settings {
    /// Reads the settings from TOML; what it leaves out keeps its default.
    pub fn parse(text: &str) -> Result<Settings, String> {
        let mut table: toml::Table = toml::from_str(DEFAULT).map_err(|error| error.to_string())?;
        overlay(&mut table, toml::from_str(text).map_err(|error| error.to_string())?);
        let file: File = table.try_into().map_err(|error: toml::de::Error| error.to_string())?;
        file.check()
    }

    /// Reads the file, or writes it with the defaults when there is none.
    pub fn load(path: &Path) -> Result<Settings, String> {
        match std::fs::read_to_string(path) {
            Ok(text) => Settings::parse(&text).map_err(|error| format!("{} is not valid: {}", path.display(), error.trim_end())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let folder = path.parent().map_or(Ok(()), std::fs::create_dir_all);
                folder.and_then(|()| std::fs::write(path, DEFAULT)).map_err(|error| format!("cannot write {}: {error}", path.display()))?;
                Ok(Settings::default())
            }
            Err(error) => Err(format!("cannot read {}: {error}", path.display())),
        }
    }

    /// Milliseconds of playtime on this day, or `None` without a limit.
    pub fn limit(&self, day: Weekday) -> Option<i64> {
        self.limits[usize::try_from(day.to_monday_zero_offset()).unwrap_or(0)]
    }

    /// `04:00`
    pub fn reset_text(&self) -> String {
        format!("{:02}:{:02}", self.reset.hour(), self.reset.minute())
    }
}

/// Puts what `over` sets into `under`, table by table.
fn overlay(under: &mut toml::Table, over: toml::Table) {
    for (key, value) in over {
        match (under.get_mut(&key), value) {
            (Some(toml::Value::Table(under)), toml::Value::Table(over)) => overlay(under, over),
            (_, value) => {
                under.insert(key, value);
            }
        }
    }
}

impl File {
    fn check(self) -> Result<Settings, String> {
        let days = self.daily_time;
        let named = [
            ("monday", days.monday),
            ("tuesday", days.tuesday),
            ("wednesday", days.wednesday),
            ("thursday", days.thursday),
            ("friday", days.friday),
            ("saturday", days.saturday),
            ("sunday", days.sunday),
        ];
        let mut limits = [None; 7];
        for (slot, (day, hours)) in limits.iter_mut().zip(named) {
            if !(0.0..=HOURS_PER_DAY).contains(&hours) {
                return Err(format!("{day} = {hours} must be from 0 to 24 hours"));
            }
            *slot = (hours < HOURS_PER_DAY).then_some((hours * MILLIS_PER_HOUR).round() as i64);
        }
        let reset = Time::strptime("%H:%M", &self.reset.time).map_err(|_| format!("the reset time \"{}\" must look like \"04:00\"", self.reset.time))?;
        let zone = match self.reset.timezone.as_str() {
            SYSTEM_ZONE => TimeZone::system(),
            name => TimeZone::get(name).map_err(|_| format!("there is no time zone \"{name}\""))?,
        };
        let mut warnings = Vec::new();
        for warning in self.warnings {
            warnings.push((minutes("a warning's minutes", warning.minutes)?, warning.message));
        }
        warnings.sort_by_key(|(left, _)| std::cmp::Reverse(*left));
        Ok(Settings {
            limits,
            reset,
            zone,
            bar_from: minutes("show_last_minutes", self.bossbar.show_last_minutes)?,
            bar_color: color(&self.bossbar.color)?,
            bar_message: self.bossbar.message,
            messages: self.messages,
            afk: self.afk.check()?,
            warnings,
        })
    }
}

fn minutes(what: &str, value: f64) -> Result<i64, String> {
    if (0.0..=HOURS_PER_DAY * 60.0).contains(&value) { Ok((value * MILLIS_PER_MINUTE).round() as i64) } else { Err(format!("{what} = {value} must be from 0 to 1440")) }
}

fn color(name: &str) -> Result<BossBarColor, String> {
    Ok(match name.to_ascii_lowercase().as_str() {
        "pink" => BossBarColor::Pink,
        "blue" => BossBarColor::Blue,
        "red" => BossBarColor::Red,
        "green" => BossBarColor::Green,
        "yellow" => BossBarColor::Yellow,
        "purple" => BossBarColor::Purple,
        "white" => BossBarColor::White,
        _ => return Err(format!("there is no bar color \"{name}\"")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: i64 = 3_600_000;

    #[test]
    fn the_defaults_are_what_the_file_says() {
        let settings = Settings::default();
        for day in [Weekday::Monday, Weekday::Tuesday, Weekday::Wednesday, Weekday::Thursday, Weekday::Friday] {
            assert_eq!(settings.limit(day), Some(2 * HOUR), "{day:?}");
        }
        assert_eq!(settings.limit(Weekday::Saturday), Some(4 * HOUR));
        assert_eq!(settings.limit(Weekday::Sunday), Some(4 * HOUR));
        assert_eq!(settings.reset_text(), "04:00");
        assert_eq!(settings.bar_from, HOUR / 2);
        assert_eq!((settings.afk.after, settings.afk.warn_before), (Some(HOUR / 6), HOUR / 60));
        assert_eq!(settings.warnings.iter().map(|(left, _)| left / 60_000).collect::<Vec<_>>(), [30, 15, 2]);
    }

    #[test]
    fn a_file_may_set_only_some_things() {
        let settings = Settings::parse("warnings = []\n[daily_time]\nfriday = 3\nsunday = 24\nmonday = 0\n[bossbar]\ncolor = \"Red\"\n").unwrap();
        assert_eq!(settings.limit(Weekday::Friday), Some(3 * HOUR));
        assert_eq!(settings.limit(Weekday::Sunday), None);
        assert_eq!(settings.limit(Weekday::Monday), Some(0));
        assert_eq!(settings.limit(Weekday::Saturday), Some(4 * HOUR));
        assert_eq!(settings.bar_color, BossBarColor::Red);
        assert!(settings.warnings.is_empty());
    }

    #[test]
    fn afk_players_may_stay_or_go_unwarned() {
        let afk = |text: &str| Settings::parse(text).map(|settings| (settings.afk.after, settings.afk.warn_before)).unwrap();
        assert_eq!(afk("afk.minutes = 0"), (None, 0));
        assert_eq!(afk("afk.minutes = 5"), (Some(HOUR / 12), HOUR / 60));
        assert_eq!(afk("afk.warn_minutes_before = 0"), (Some(HOUR / 6), 0));
        assert_eq!(afk("afk.minutes = 1"), (Some(HOUR / 60), 0));
    }

    #[test]
    fn mistakes_are_named() {
        for (text, part) in [
            ("[daily_time]\nmonday = 25", "monday = 25 must be"),
            ("[daily_time]\nmonday = -1", "monday = -1 must be"),
            ("[daily_time]\nmonday = nan", "must be from 0 to 24"),
            ("[daily_time]\nmoonday = 2", "moonday"),
            ("[daily_time]\nmonday = \"two\"", "invalid type"),
            ("[reset]\ntime = \"4 am\"", "must look like"),
            ("[reset]\ntime = \"25:00\"", "must look like"),
            ("[reset]\ntimezone = \"Perth\"", "no time zone \"Perth\""),
            ("[bossbar]\ncolor = \"orange\"", "no bar color \"orange\""),
            ("[[warnings]]\nminutes = -1\nmessage = \"\"", "must be from 0 to 1440"),
            ("[afk]\nminutes = -5", "afk minutes = -5 must be from 0 to 1440"),
            ("[afk]\nminute = 5", "minute"),
            ("[daily_time", "TOML parse error"),
        ] {
            let error = Settings::parse(text).unwrap_err();
            assert!(error.contains(part), "{text:?} gave {error:?}");
        }
    }
}
