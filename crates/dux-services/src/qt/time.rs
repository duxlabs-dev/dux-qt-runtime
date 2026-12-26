//! Local wall clock times, as QDateTime stores and prints them.

use jiff::tz::TimeZone;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const JULIAN_EPOCH: i64 = 2440588;
const DAY_MS: i64 = 86_400_000;

/// Milliseconds since 1970 in UTC.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DateTime(pub i64);

/// A date and time of day in the local time zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Local {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub millisecond: u32,
}

impl DateTime {
    pub fn now() -> Self {
        SystemTime::now().into()
    }

    pub fn from_secs(secs: i64) -> Self {
        Self(secs.saturating_mul(1000))
    }

    pub fn secs(self) -> i64 {
        self.0.div_euclid(1000)
    }

    /// Whole seconds from this time to another.
    pub fn secs_to(self, other: Self) -> i64 {
        other.0.saturating_sub(self.0) / 1000
    }

    pub fn local(self) -> Local {
        let (days, ms) = self.julian();
        let (year, month, day) = civil(days - JULIAN_EPOCH);
        Local {
            year,
            month,
            day,
            hour: ms / 3_600_000,
            minute: ms / 60_000 % 60,
            second: ms / 1000 % 60,
            millisecond: ms % 1000,
        }
    }

    /// The local date as a Julian day, and the milliseconds since its midnight.
    pub fn julian(self) -> (i64, u32) {
        let local = self.0.saturating_add(offset_at(self.secs()) * 1000);
        (local.div_euclid(DAY_MS).saturating_add(JULIAN_EPOCH), local.rem_euclid(DAY_MS) as u32)
    }

    pub fn from_julian(day: i64, ms: u32) -> Self {
        let local = day.saturating_sub(JULIAN_EPOCH).saturating_mul(DAY_MS).saturating_add(ms.into());
        // The offset belongs to the instant looked for, so guess it and correct the guess once.
        let secs = local.div_euclid(1000);
        let guess = offset_at(secs);
        Self(local.saturating_sub(offset_at(secs.saturating_sub(guess)) * 1000))
    }

    pub fn from_utc_julian(day: i64, ms: u32) -> Self {
        Self(day.saturating_sub(JULIAN_EPOCH).saturating_mul(DAY_MS).saturating_add(ms.into()))
    }

    /// `yyyy-MM-dd hh:mm:ss`
    pub fn format(self) -> String {
        let l = self.local();
        format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", l.year, l.month, l.day, l.hour, l.minute, l.second)
    }

    /// `yyyy-MM-dd hh:mm:ss.zzz`
    pub fn format_ms(self) -> String {
        format!("{}.{:03}", self.format(), self.local().millisecond)
    }

    /// `Qt::ISODate`, which leaves the offset of a local time out.
    pub fn iso(self) -> String {
        self.format().replacen(' ', "T", 1)
    }
}

impl From<SystemTime> for DateTime {
    fn from(time: SystemTime) -> Self {
        let ms = |span: Duration| i64::try_from(span.as_millis()).unwrap_or(i64::MAX);
        Self(match time.duration_since(UNIX_EPOCH) {
            Ok(after) => ms(after),
            Err(before) => -ms(before.duration()),
        })
    }
}

fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month as u32, (doy - (153 * mp + 2) / 5 + 1) as u32)
}

/// Seconds the local time is ahead of UTC at an instant.
fn offset_at(secs: i64) -> i64 {
    // Outside of the years that a time zone is known for, times are UTC.
    jiff::Timestamp::from_second(secs).map_or(0, |time| TimeZone::system().to_offset(time).seconds().into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_round_trip() {
        for secs in [0, 951_782_400, 1_700_000_000, 1_711_846_800, 1_793_000_000, -86_401] {
            let time = DateTime(secs * 1000 + 123);
            let (day, ms) = time.julian();
            assert_eq!(DateTime::from_julian(day, ms), time);
        }
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(11_016), (2000, 2, 29));
    }

    #[test]
    fn extreme_times_do_not_overflow() {
        _ = DateTime::from_julian(i64::MIN, u32::MAX).format();
        _ = DateTime(i64::MAX).format_ms();
        _ = DateTime(i64::MIN).julian();
    }
}
