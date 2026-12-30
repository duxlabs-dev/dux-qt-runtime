//! Dates as milliseconds since the epoch, and the text forms QML reads.

/// Days since 1970-01-01 of a proleptic Gregorian date.
pub fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// `2020-01-31`, `2020-01-31T10:20:30.5Z`, with an offset or in local time.
pub fn parse(s: &str) -> Option<f64> {
    iso(s, false).map(|(ms, _)| ms)
}

fn number(s: &str, width: usize) -> Option<i64> {
    if s.len() != width || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

// Qt allows a fraction of the last field, including a minute or hour.
// Keep it separate so rounding cannot turn an invalid field into a valid one.
fn clock(s: &str, normalize: bool) -> Option<i64> {
    let (whole, fraction) = s.split_once(['.', ',']).map_or((s, None), |(w, f)| (w, Some(f)));
    let mut fields = whole.split(':');
    let hour = number(fields.next()?, 2)?;
    let minute = fields.next();
    let second = fields.next();
    let unit = if second.is_some() {
        1_000
    } else if minute.is_some() {
        60_000
    } else {
        3_600_000
    };
    let minute = number(minute.unwrap_or("00"), 2)?;
    let second = number(second.unwrap_or("00"), 2)?;
    if fields.next().is_some() || hour > 24 || minute > 59 || second > 59 + i64::from(normalize) {
        return None;
    }
    let mut ms = ((hour * 60 + minute) * 60 + second) * 1000;
    if let Some(f) = fraction {
        if f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let n = f.len().min(9);
        let scale = 10_i64.pow(n as u32);
        ms += (number(&f[..n], n)? * unit + scale / 2) / scale;
    }
    (normalize || ms <= 86_400_000).then_some(ms)
}

fn zone(s: &str, format: bool) -> Option<i64> {
    if s.starts_with(['Z', 'z']) {
        // Qt's formatters don't mind what follows.
        return (format || s.len() == 1).then_some(0);
    }
    let rest = &s[1..];
    let (h, m) = match rest.split_once(':') {
        Some(pair) => pair,
        None if rest.len() <= 2 => (rest, "00"),
        None => (rest.get(..2)?, rest.get(2..)?),
    };
    if !(1..=2).contains(&h.len()) || !(1..=2).contains(&m.len()) {
        return None;
    }
    let minutes = number(m, m.len())?;
    let offset = number(h, h.len())? * 60 + minutes;
    (minutes < 60 && offset <= 16 * 60).then_some(if s.starts_with('-') { -offset } else { offset })
}

fn iso(s: &str, format: bool) -> Option<(f64, Option<i16>)> {
    let (date, time) = s.split_once(['T', 't', ' ']).map_or((s, None), |(d, t)| (d, Some(t)));
    let mut parts = date.splitn(3, '-');
    let y = number(parts.next()?, 4)?;
    let m = number(parts.next()?, 2)?;
    let d = number(parts.next()?, 2)?;
    // An ISO literal needs a real calendar date. The formatters also
    // accept JS dates, which carry excess days into the next month.
    if m > 12 || d > 31 {
        return None;
    }
    if !format && (y == 0 || tz::UtcDateTime::new(y as i32, m as u8, d as u8, 0, 0, 0, 0).is_err()) {
        return None;
    }
    let mut ms = days(y, m, d) * 86_400_000;
    if let Some(time) = time {
        let i = time.find(['Z', 'z', '+', '-']).unwrap_or(time.len());
        let (wall, offset) = time.split_at(i);
        ms += clock(wall, format)?;
        if !offset.is_empty() {
            let minutes = zone(offset, format)?;
            // Qt formats a zoned ISO string in its own zone.
            return Some(((ms - minutes * 60_000) as f64, Some(minutes as i16)));
        }
    }
    Some((local_to_utc(ms as f64), None))
}

pub(crate) fn for_format(s: &str, kind: u8) -> Option<(f64, Option<i16>)> {
    if kind == 1 && !s.contains(['T', 't', ' ', '-']) {
        return Some((local_to_utc(clock(s, false)? as f64), None));
    }
    iso(if kind == 0 { s.get(..10)? } else { s }, true)
}

/// Reads a wall clock time in the system's zone.
pub(crate) fn local_to_utc(ms: f64) -> f64 {
    psychoscript::qml_text_utc(ms, &crate::civil::Clock)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_iso_dates() {
        assert_eq!(parse("1970-01-02T00:00Z"), Some(86_400_000.0));
        assert_eq!(parse("2000-02-29T12:00:00Z"), Some(951_825_600_000.0));
        assert_eq!(parse("2000-02-29T12:00:00+02:00"), Some(951_818_400_000.0));
        assert_eq!(parse("2000-13-01"), None);
        assert_eq!(parse("soon"), None);
    }

    #[test]
    fn rejects_out_of_range_dates_before_conversion() {
        for s in [
            "9223372036854775807-01-01",
            "300000000-03-01",
            "10000-01-01",
            "0000-01-01",
            "1900-02-29",
            "2024-04-31",
            "2024-02-01T24:01",
            "2024-02-01T23:60",
            "2024-02-01T23:59:60",
            "2024-02-01TNaN:00",
            "2024-02-01T00:inf",
            "2024-02-01T00:00:1e100",
            "2024-02-01T00:00+16:01",
            "2024-02-01T00:00+01:60",
            "2024-02-01T00:00+é2",
            "2024-02-01T00:00Z05",
            "2024-02-01T00:00Z05:30",
        ] {
            assert!(crate::coerce::literal(crate::Ty::Date, s).is_none(), "{s}");
        }
        assert_eq!(parse("0001-01-01T00:00Z"), Some(-62_135_596_800_000.));
        assert_eq!(parse("9999-12-31T23:59:59.999Z"), Some(253_402_300_799_999.));
        assert_eq!(parse("1970-01-01T24:00Z"), Some(86_400_000.));
        assert_eq!(parse("1970-01-01T12:15.5+12:15"), Some(30_000.));
        assert_eq!(parse("1970-01-01T00:00:00.1235Z"), Some(124.));
    }
}
