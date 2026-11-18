//! The time words `sigil search --since` and `--until` take.

use jiff::civil::Date;
use jiff::{Span, Timestamp, ToSpan, Zoned};

const EXPECTED: &str = "expected today, yesterday, a span such as 3h, 2d or 1w, a date such as 2026-11-17, or an RFC 3339 time";

pub fn since(text: &str) -> Result<Timestamp, String> {
    when(text, &Zoned::now(), false)
}

pub fn until(text: &str) -> Result<Timestamp, String> {
    when(text, &Zoned::now(), true)
}

/// The instant `text` names, read in `now`'s time zone. A day form (today, yesterday, a date)
/// names that day's local midnight, or with `day_end` the next day's, so an `--until` day
/// includes the whole day. A span counts back from `now`.
fn when(text: &str, now: &Zoned, day_end: bool) -> Result<Timestamp, String> {
    let text = text.trim();
    if let Ok(time) = text.parse::<Timestamp>() {
        return Ok(time);
    }
    let date = match text {
        "today" => Some(now.date()),
        "yesterday" => Some(now.date().yesterday().map_err(|e| e.to_string())?),
        // Date's parser also takes a datetime and drops its time, so only YYYY-MM-DD counts.
        _ if text.len() == 10 => text.parse::<Date>().ok(),
        _ => None,
    };
    if let Some(date) = date {
        let date = if day_end {
            date.tomorrow().map_err(|e| e.to_string())?
        } else {
            date
        };
        let midnight = date.to_zoned(now.time_zone().clone());
        return midnight
            .map(|day| day.timestamp())
            .map_err(|e| e.to_string());
    }
    if let Some(span) = span(text) {
        return now
            .checked_sub(span)
            .map(|then| then.timestamp())
            .map_err(|e| e.to_string());
    }
    Err(EXPECTED.into())
}

/// A count of minutes, hours, days or weeks, such as `90m` or `2d`.
fn span(text: &str) -> Option<Span> {
    let unit = text.chars().last()?;
    let count = i64::from(text[..text.len() - unit.len_utf8()].parse::<u32>().ok()?);
    match unit {
        'm' => Some(count.minutes()),
        'h' => Some(count.hours()),
        'd' => Some(count.days()),
        'w' => Some(count.weeks()),
        _ => None,
    }
}

#[cfg(test)]
#[path = "when_tests.rs"]
mod tests;
