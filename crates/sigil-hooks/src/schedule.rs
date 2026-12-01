use std::fmt;

use jiff::Timestamp;
use jiff::civil::{Date, Time, Weekday};
use jiff::tz::TimeZone;
use serde::{Deserialize, Deserializer, Serialize};

/// A local time on chosen weekdays. Each chosen day has exactly one slot. A time that a DST gap
/// skips moves forward by the gap's length, so 02:30 in a 02:00 to 03:00 gap runs at 03:30. A
/// time that a DST fold repeats runs at its first occurrence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Schedule {
    #[serde(default = "WeekdaySet::all")]
    pub weekdays: WeekdaySet,
    pub at: Time,
}

/// The instant one scheduled run belongs to, whoever fires it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Slot(pub Timestamp);

impl Slot {
    /// Safe in file names, and sorts by time.
    pub fn key(self) -> String {
        self.0.strftime("%Y%m%dT%H%M%SZ").to_string()
    }
}

impl Schedule {
    /// The slots after `from`, up to and including `to`.
    pub fn slots_between(&self, from: Timestamp, to: Timestamp, tz: &TimeZone) -> Vec<Slot> {
        let mut slots = Vec::new();
        let mut day = from.to_zoned(tz.clone()).date();
        let last = to.to_zoned(tz.clone()).date();
        while day <= last {
            slots.extend(
                self.on(day, tz)
                    .filter(|slot| from < slot.0 && slot.0 <= to),
            );
            let Ok(next) = day.tomorrow() else { break };
            day = next;
        }
        slots
    }

    /// The latest slot at or before `now`.
    pub fn latest_due(&self, now: Timestamp, tz: &TimeZone) -> Option<Slot> {
        let mut day = now.to_zoned(tz.clone()).date();
        for _ in 0..8 {
            if let Some(slot) = self.on(day, tz).filter(|slot| slot.0 <= now) {
                return Some(slot);
            }
            day = day.yesterday().ok()?;
        }
        None
    }

    fn on(&self, day: Date, tz: &TimeZone) -> Option<Slot> {
        if !self.weekdays.contains(day.weekday()) {
            return None;
        }
        let zoned = day.to_datetime(self.at).to_zoned(tz.clone()).ok()?;
        Some(Slot(zoned.timestamp()))
    }
}

impl fmt::Display for Schedule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at {}", self.weekdays, self.at.strftime("%H:%M"))
    }
}

/// One bit per weekday, Monday in the lowest.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct WeekdaySet(u8);

pub(crate) const DAYS: [(Weekday, &str); 7] = [
    (Weekday::Monday, "mon"),
    (Weekday::Tuesday, "tue"),
    (Weekday::Wednesday, "wed"),
    (Weekday::Thursday, "thu"),
    (Weekday::Friday, "fri"),
    (Weekday::Saturday, "sat"),
    (Weekday::Sunday, "sun"),
];

impl WeekdaySet {
    pub fn all() -> WeekdaySet {
        WeekdaySet(0x7f)
    }

    pub fn of(days: impl IntoIterator<Item = Weekday>) -> WeekdaySet {
        WeekdaySet(days.into_iter().fold(0, |set, day| set | bit(day)))
    }

    pub fn contains(self, day: Weekday) -> bool {
        self.0 & bit(day) != 0
    }
}

fn bit(day: Weekday) -> u8 {
    1 << day.to_monday_zero_offset()
}

impl fmt::Display for WeekdaySet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            0x7f => f.write_str("every day"),
            0x1f => f.write_str("weekdays"),
            0x60 => f.write_str("weekends"),
            _ => {
                let names: Vec<&str> = DAYS
                    .iter()
                    .filter(|(day, _)| self.contains(*day))
                    .map(|(_, name)| *name)
                    .collect();
                f.write_str(&names.join(","))
            }
        }
    }
}

impl fmt::Debug for WeekdaySet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "WeekdaySet({self})")
    }
}

impl<'de> Deserialize<'de> for WeekdaySet {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<WeekdaySet, D::Error> {
        let names = Vec::<String>::deserialize(deserializer)?;
        let day = |name: &String| {
            DAYS.iter()
                .find(|(day, short)| {
                    let full = format!("{day:?}").to_lowercase();
                    *name == **short || *name == full
                })
                .map(|(day, _)| *day)
                .ok_or_else(|| format!("{name:?} is not a weekday, such as mon or monday"))
        };
        let days = names.iter().map(day).collect::<Result<Vec<_>, _>>();
        match days.map_err(serde::de::Error::custom)? {
            days if days.is_empty() => Err(serde::de::Error::custom(
                "weekdays is empty, so the hook never runs; leave it out to run every day",
            )),
            days => Ok(WeekdaySet::of(days)),
        }
    }
}

#[cfg(test)]
#[path = "schedule_tests.rs"]
mod tests;
