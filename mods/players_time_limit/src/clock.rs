//! Which day a moment counts towards, and how long a stretch of time reads.

use std::time::{Duration, Instant};

use jiff::Timestamp;
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;

/// A moment, twice: by the calendar, for which day it is, and by a clock that only runs forward, for how long someone
/// has played.
#[derive(Debug, Clone, Copy)]
pub struct Moment {
    pub calendar: Timestamp,
    pub running: Duration,
}

/// The computer's own clocks.
pub fn system() -> impl Fn() -> Moment + Send {
    let start = Instant::now();
    move || Moment { calendar: Timestamp::now(), running: start.elapsed() }
}

/// The day `at` counts towards: until `reset` in the morning, still the day before.
pub fn play_day(at: Timestamp, zone: &TimeZone, reset: Time) -> Date {
    let local = at.to_zoned(zone.clone());
    if local.time() < reset { local.date().yesterday().unwrap_or(Date::MIN) } else { local.date() }
}

/// Whether time used on the day `saved` no longer counts on the day `today`. A day back is a clock change or a new time
/// zone and gives no fresh time; further back, the saved day came from a clock that was wrong.
pub fn is_over(saved: Date, today: Date) -> bool {
    today > saved || saved.yesterday().is_ok_and(|before| today < before)
}

/// `1h 30m`, `29m 59s` or `45s`: seconds only within the last hour.
pub fn length(seconds: i64) -> String {
    let seconds = seconds.max(0);
    let (hours, minutes, rest) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    let parts = if hours > 0 { [(hours, "h"), (minutes, "m")] } else { [(minutes, "m"), (rest, "s")] };
    let text: Vec<String> = parts.iter().filter(|(count, _)| *count > 0).map(|(count, unit)| format!("{count}{unit}")).collect();
    if text.is_empty() { "0s".to_owned() } else { text.join(" ") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::{date, time};

    const RESET: Time = time(4, 0, 0, 0);

    fn day(text: &str, zone: &str) -> Date {
        let zone = TimeZone::get(zone).unwrap();
        play_day(text.parse().unwrap(), &zone, RESET)
    }

    #[test]
    fn a_day_starts_at_the_reset() {
        // 2027-01-02 is a Saturday. Perth is 8 hours ahead of UTC.
        assert_eq!(day("2027-01-01T19:59:59Z", "Australia/Perth"), date(2027, 1, 1));
        assert_eq!(day("2027-01-01T20:00:00Z", "Australia/Perth"), date(2027, 1, 2));
        assert_eq!(play_day("2027-01-01T16:00:00Z".parse().unwrap(), &TimeZone::get("Australia/Perth").unwrap(), Time::midnight()), date(2027, 1, 2));
    }

    #[test]
    fn daylight_saving_moves_the_reset_with_the_wall_clock() {
        // New York: clocks go forward on 2027-03-14 and back on 2027-11-07, both at 2:00.
        assert_eq!(day("2027-03-14T07:59:00Z", "America/New_York"), date(2027, 3, 13));
        assert_eq!(day("2027-03-14T08:00:00Z", "America/New_York"), date(2027, 3, 14));
        assert_eq!(day("2027-11-07T08:59:00Z", "America/New_York"), date(2027, 11, 6));
        assert_eq!(day("2027-11-07T09:00:00Z", "America/New_York"), date(2027, 11, 7));
    }

    #[test]
    fn a_clock_going_back_gives_no_fresh_time() {
        let saved = date(2027, 1, 2);
        assert!(!is_over(saved, saved));
        assert!(!is_over(saved, date(2027, 1, 1)));
        assert!(is_over(saved, date(2027, 1, 3)));
        assert!(is_over(saved, date(2026, 12, 31)));
    }

    #[test]
    fn lengths_read_well() {
        for (seconds, text) in [(7200, "2h"), (7199, "1h 59m"), (3600, "1h"), (1799, "29m 59s"), (120, "2m"), (45, "45s"), (0, "0s"), (-5, "0s")] {
            assert_eq!(length(seconds), text);
        }
    }
}
