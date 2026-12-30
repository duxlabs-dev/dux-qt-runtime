//! Share one system zone between the Date constructor, its getters and Qt formatting.
use crate::{
    Engine, Ty, Value,
    strings::{Date, Format, Locale, Time, Width, Zone},
};
use psychoscript::ClockProvider;
use std::{
    cell::RefCell,
    time::{Duration, Instant},
};
use tz::{LocalTimeType, TimeZone, UtcDateTime};

pub struct Clock;
type SystemZone = (Option<std::time::SystemTime>, Option<String>);

struct Rules {
    zone: TimeZone,
    interval: Option<(std::ops::Range<i64>, LocalTimeType)>,
    name: String,
    checked: Instant,
    tz: Option<String>,
    local: Option<SystemZone>,
}
impl Rules {
    fn at(&mut self, second: i64) -> Option<LocalTimeType> {
        if let Some((range, kind)) = self.interval.as_ref()
            && range.contains(&second)
        {
            return Some(*kind);
        }
        let zone = self.zone.as_ref();
        let kind = zone.find_local_time_type(second).ok()?;
        // Transition times are Unix seconds only without leap corrections. Beyond the table
        // a recurring rule can change the offset again, so only keep intervals with an end.
        let changes = zone.transitions();
        if zone.leap_seconds().is_empty() && changes.last().is_some_and(|last| second < last.unix_leap_time()) {
            let i = changes.partition_point(|t| t.unix_leap_time() <= second);
            let start = changes[..i].last().map_or(i64::MIN, |t| t.unix_leap_time());
            self.interval = Some((start..changes[i].unix_leap_time(), *kind));
        }
        Some(*kind)
    }
}

thread_local! {static RULES:RefCell<Option<Rules>>=const{RefCell::new(None)};}
pub fn refresh() {
    RULES.with(|r| r.replace(None));
}
impl ClockProvider for Clock {
    fn now_ms(&self) -> Result<f64, String> {
        psychoscript::SystemClock.now_ms()
    }
    fn utc_offset_ms(&self, ms: f64) -> (f64, String) {
        offset(ms, |t| t.map_or_else(|| (0., "UTC".into()), |t| (millis(t), t.time_zone_designation().into())))
    }
    fn utc_offset(&self, ms: f64) -> f64 {
        offset(ms, |t| t.map_or(0., millis))
    }
}

fn millis(t: &LocalTimeType) -> f64 {
    f64::from(t.ut_offset()) * 1000.
}

#[cfg(not(windows))]
fn system_name() -> Option<String> {
    std::fs::canonicalize("/etc/localtime").ok()?.to_str()?.split_once("/zoneinfo/").map(|(_, n)| n.to_owned())
}

#[cfg(not(windows))]
fn system(_: Option<&str>) -> Option<TimeZone> {
    TimeZone::local().ok()
}

#[cfg(not(windows))]
fn bundled(_: &str) -> Option<TimeZone> {
    None
}

/// Windows has names of its own for zones, and no files with their rules.
#[cfg(windows)]
fn system_name() -> Option<String> {
    jiff::tz::TimeZone::try_system().ok()?.iana_name().map(String::from)
}

#[cfg(windows)]
fn system(name: Option<&str>) -> Option<TimeZone> {
    bundled(name?)
}

#[cfg(windows)]
fn bundled(name: &str) -> Option<TimeZone> {
    TimeZone::from_tz_data(jiff_tzdb::get(name.trim_start_matches(':'))?.1).ok()
}

fn check_zone(rules: &mut Option<Rules>, tz: Option<String>, mut probe: impl FnMut() -> SystemZone) {
    // A valid TZ overrides the system zone. Keep checking the latter if parsing
    // failed, or if TZ itself names localtime or a path to the system file.
    let mut local = None;
    if let Some(r) = rules
        && r.tz == tz
    {
        if r.local.is_some() {
            local = Some(probe());
        }
        if r.local == local {
            r.checked = Instant::now();
            return;
        }
    }
    let explicit = tz.as_deref().and_then(|s| TimeZone::from_posix_tz(s).ok().or_else(|| bundled(s)));
    if local.is_none()
        && (explicit.is_none()
            || tz.as_deref().is_some_and(|s| {
                let path = s.trim_start_matches(':');
                path == "localtime" || path.starts_with('/')
            }))
    {
        local = Some(probe());
    }
    let id = local.as_ref().and_then(|(_, name)| name.as_deref());
    let zone = explicit.or_else(|| system(id)).unwrap_or_else(TimeZone::utc);
    let name = tz.as_deref().or(id).unwrap_or_default().to_owned();
    *rules = Some(Rules { zone, interval: None, name, checked: Instant::now(), tz, local });
}

/// Hands `read` what applies at `ms` in the system's zone, whose rules are read again when they change.
fn offset<R>(ms: f64, read: impl FnOnce(Option<&LocalTimeType>) -> R) -> R {
    RULES.with_borrow_mut(|rules| {
        if rules.as_ref().is_none_or(|r| r.checked.elapsed() >= Duration::from_secs(1)) {
            check_zone(rules, std::env::var("TZ").ok(), || {
                (std::fs::metadata("/etc/localtime").and_then(|m| m.modified()).ok(), system_name())
            });
        }
        read(rules.as_mut().and_then(|r| r.at((ms / 1000.).floor() as i64)).as_ref())
    })
}

/// `1970-01-01T00:00:00.005` in local time, and the zone's short name.
pub fn iso(ms: f64) -> Option<(String, String)> {
    let (d, t, _, zone) = local(ms)?;
    let text = format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}",
        d.year, d.month, d.day, t.hour, t.minute, t.second, t.millis
    );
    Some((text, zone))
}

fn local(ms: f64) -> Option<(Date, Time, i16, String)> {
    parts(ms, None)
}

fn parts(ms: f64, fixed: Option<i16>) -> Option<(Date, Time, i16, String)> {
    if !ms.is_finite() || ms.abs() > 8.64e15 {
        return None;
    }
    let (offset, abbr) = match fixed {
        None => Clock.utc_offset_ms(ms),
        Some(0) => (0., "UTC".to_owned()),
        Some(n) => {
            let sign = if n < 0 { '-' } else { '+' };
            (f64::from(n) * 60000., format!("UTC{sign}{:02}:{:02}", n.abs() / 60, n.abs() % 60))
        }
    };
    let t = (ms + offset) as i64;
    let d = UtcDateTime::from_timespec(t.div_euclid(1000), 0).ok()?;
    Some((
        Date { year: d.year(), month: d.month(), day: d.month_day() },
        Time { hour: d.hour(), minute: d.minute(), second: d.second(), millis: t.rem_euclid(1000) as u16 },
        (offset / 60000.) as i16,
        abbr,
    ))
}
pub fn width(f: Option<&Value>) -> Width {
    match f.map(Value::number).unwrap_or_default() as i32 {
        1 => Width::Short,
        2 => Width::Narrow,
        _ => Width::Long,
    }
}
/// There Qt asks Foundation for the names of time zones: it calls UTC Greenwich Mean Time and has fewer short names.
const MAC: bool = cfg!(target_os = "macos");
/// Zones on Greenwich time in winter only, which Foundation doesn't name then.
const BRITISH: [&str; 8] = [
    "Europe/London",
    "Europe/Dublin",
    "Europe/Belfast",
    "Europe/Jersey",
    "Europe/Guernsey",
    "Europe/Isle_of_Man",
    "GB",
    "Eire",
];

fn zone_names(l: &Locale, ms: f64, offset: i16, abbr: &str) -> Option<(String, String)> {
    use icu_datetime::{
        NoCalendarFormatter,
        fieldsets::zone::{LocalizedOffsetLong, LocalizedOffsetShort, SpecificLong, SpecificShort},
        input::{TimeZone, UtcOffset},
    };
    let name = RULES.with_borrow(|rules| rules.as_ref().map(|r| r.name.clone()))?;
    let name = name.trim_start_matches(':');
    let mut zone = TimeZone::from_iana_id(name);
    if MAC && zone == TimeZone::from_iana_id("UTC") {
        zone = TimeZone::from_iana_id("Africa/Abidjan");
    }
    if zone == TimeZone::UNKNOWN || zone == TimeZone::from_iana_id("UTC") {
        return None;
    }
    let zone = zone
        .with_offset(UtcOffset::try_from_seconds(i32::from(offset) * 60).ok())
        .with_zone_name_timestamp(icu_time::zone::ZoneNameTimestamp::from_epoch_seconds((ms / 1000.).floor() as i64));
    let locale = if l.name() == "C" { "en-US".to_owned() } else { l.name().replace('_', "-") }
        .parse::<icu_locale_core::Locale>()
        .ok()?;
    let long = NoCalendarFormatter::try_new(locale.clone().into(), SpecificLong).ok()?.format(&zone).to_string();
    if MAC {
        let there = locale.clone();
        let short = NoCalendarFormatter::try_new(locale.into(), SpecificShort).ok()?.format(&zone).to_string();
        if offset != 0 {
            return Some((short, long));
        }
        let zero =
            NoCalendarFormatter::try_new(there.clone().into(), LocalizedOffsetShort).ok()?.format(&zone).to_string();
        if BRITISH.contains(&name) {
            let long = NoCalendarFormatter::try_new(there.into(), LocalizedOffsetLong).ok()?.format(&zone).to_string();
            return Some((zero, long));
        }
        // Only English has a short name for it.
        let named = short != "GMT" || l.name() == "C" || l.name().starts_with("en_");
        return Some((if named { short } else { zero }, long));
    }
    let short = if l.name() == "C" || l.name().starts_with("en_") || (offset == 0 && abbr == "GMT") {
        abbr.to_owned()
    } else {
        NoCalendarFormatter::try_new(locale.into(), SpecificShort).ok()?.format(&zone).to_string()
    };
    Some((short, long))
}
pub fn format(l: &Locale, kind: u8, ms: f64, fmt: Format<'_>) -> String {
    format_in_zone(l, kind, ms, fmt, None)
}

fn format_in_zone(l: &Locale, kind: u8, ms: f64, fmt: Format<'_>, fixed: Option<i16>) -> String {
    let Some((date, time, minutes_east, abbreviation)) = parts(ms, fixed) else { return String::new() };
    // A date alone never shows its zone, whose names are dear to find.
    let needs_zone = kind != 0
        && match fmt {
            Format::Pattern(p) => p.contains('t'),
            Format::Locale(w) => l.time_format(w).contains('t'),
            Format::Numeric(n) => n == 8,
        };
    // QTime has no date. Qt uses today's offset when it needs a zone.
    let zone_ms = if needs_zone && kind == 1 { Clock.now_ms().unwrap_or(ms) } else { ms };
    let (minutes_east, abbreviation) = if zone_ms != ms {
        let (offset, abbr) = Clock.utc_offset_ms(zone_ms);
        ((offset / 60000.) as i16, abbr)
    } else {
        (minutes_east, abbreviation)
    };
    let names = if needs_zone && fixed.is_none() { zone_names(l, zone_ms, minutes_east, &abbreviation) } else { None };
    let zone = Zone {
        minutes_east,
        abbreviation: names.as_ref().map_or(&abbreviation, |n| &n.0),
        long_name: names.as_ref().map_or(if minutes_east == 0 { "" } else { &abbreviation }, |n| &n.1),
    };
    let mut out = String::new();
    l.format(&mut out, (kind != 1).then_some(date), (kind != 0).then_some(time), zone, fmt);
    if let Some(offset) = fixed {
        match fmt {
            Format::Numeric(0) => {
                out.push_str(" GMT");
                if offset != 0 {
                    l.format(&mut out, None, Some(time), zone, Format::Pattern("tt"));
                }
            }
            Format::Numeric(1 | 9) if offset == 0 => out.push('Z'),
            Format::Numeric(1 | 9) => l.format(&mut out, None, Some(time), zone, Format::Pattern("ttt")),
            _ => {}
        }
    }
    out
}
pub fn qt(e: &Engine, a: &[Value], kind: u8) -> Result<Value, crate::Error> {
    let mut fixed = None;
    let ms = match a.first() {
        Some(Value::Js(r)) => match e.js().unpack(r, Ty::Date) {
            Some(Value::Date(n)) => Some(n),
            _ => None,
        },
        Some(Value::Date(n)) => Some(*n),
        Some(Value::String(s)) => {
            let name = ["formatDate", "formatTime", "formatDateTime"][kind as usize];
            let text = || {
                format!(
                    "\"{s}\" is a date/time string being passed to {name}(). You should only pass time strings to {name}()."
                )
            };
            if kind == 1 && s.contains('-') && crate::date::for_format(s, 0).is_some() {
                e.warn(&crate::Error::new(text()));
            }
            let not = || crate::Error::new(format!("Invalid argument passed to {name}(): {s}"));
            let (ms, offset) = crate::date::for_format(s, kind).ok_or_else(not)?;
            fixed = offset;
            Some(ms)
        }
        _ => None,
    };
    let Some(ms) = ms else { return Ok(Value::str("")) };
    let (locale, f) = match a.get(1) {
        Some(Value::Js(r)) => (
            crate::locale::resolve(e, Some(r), "LC_TIME"),
            Format::Locale(a.get(2).map_or(Width::Short, |v| width(Some(v)))),
        ),
        Some(Value::String(s)) => (Locale::new("C"), Format::Pattern(s)),
        Some(Value::Number(n)) => (Locale::new("C"), Format::Numeric(*n as u8)),
        _ => (crate::locale::resolve(e, None, "LC_TIME"), Format::Locale(Width::Short)),
    };
    Ok(Value::str(format_in_zone(&locale, kind, ms, f, fixed)))
}

fn digits(s: &mut &str, min: usize, max: usize) -> Option<u8> {
    let n = s.bytes().take(max).take_while(u8::is_ascii_digit).count();
    if n < min {
        return None;
    }
    let v = s[..n].parse().ok()?;
    *s = &s[n..];
    Some(v)
}
fn named<'a>(s: &mut &str, values: impl Iterator<Item = (u8, &'a str)>) -> Option<u8> {
    let (i, n) = values
        .filter(|(_, n)| !n.is_empty() && s.get(..n.len()).is_some_and(|p| p.to_lowercase() == n.to_lowercase()))
        .max_by_key(|(_, n)| n.len())?;
    *s = &s[n.len()..];
    Some(i)
}
pub fn ascii(l: &Locale, s: &str) -> String {
    s.chars()
        .map(|c| match (c as u32).wrapping_sub(l.zero_digit() as u32) {
            v @ 0..=9 => (b'0' + v as u8) as char,
            _ => c,
        })
        .collect()
}
pub fn parse(l: &Locale, kind: u8, text: &str, f: Option<&Value>) -> Option<f64> {
    let w = width(f);
    let pattern = f.and_then(Value::as_str).map_or_else(
        || match kind {
            0 => l.date_format(w),
            1 => l.time_format(w),
            _ => l.datetime_format(w),
        },
        |s| s.as_ref(),
    );
    let mut p = pattern.chars().peekable();
    let input = ascii(l, text);
    let mut s = input.as_str();
    let mut date = if kind == 1 { local(Clock.now_ms().ok()?)?.0 } else { Date { year: 1900, month: 1, day: 1 } };
    let mut t = Time::default();
    let mut quoted = false;
    let mut pm = None;
    let mut offset = None;
    let mut weekday = None;
    while let Some(c) = p.next() {
        if c == '\'' && p.next_if_eq(&c).is_none() {
            quoted = !quoted;
            continue;
        }
        if quoted || !matches!(c, 'y' | 'M' | 'd' | 'h' | 'H' | 'm' | 's' | 'z' | 'A' | 'a' | 't') {
            s = s.strip_prefix(c)?;
            continue;
        }
        let mut n = 1;
        let limit = match c {
            'M' | 'd' | 'y' | 't' => 4,
            'z' => 3,
            _ => 2,
        };
        while n < limit && p.next_if_eq(&c).is_some() {
            n += 1;
        }
        let w = if n == 3 { Width::Short } else { Width::Long };
        match c {
            'y' if n == 4 => date.year = i32::from(digits(&mut s, 2, 2)?) * 100 + i32::from(digits(&mut s, 2, 2)?),
            'y' if n == 2 => date.year = 1900 + i32::from(digits(&mut s, 2, 2)?),
            'y' => s = s.strip_prefix('y')?,
            'M' if n >= 3 => date.month = named(&mut s, (0..12).map(|i| (i + 1, l.month_name(i, w, false))))?,
            'd' if n >= 3 => weekday = Some(named(&mut s, (0..7).map(|i| (i, l.day_name(i, w, false))))?),
            'M' => date.month = digits(&mut s, n, 2)?,
            'd' => date.day = digits(&mut s, n, 2)?,
            'h' | 'H' => t.hour = digits(&mut s, n, 2)?,
            'm' => t.minute = digits(&mut s, n, 2)?,
            's' => t.second = digits(&mut s, n, 2)?,
            'z' => {
                let len = s.len();
                let count = s.bytes().take(3).take_while(u8::is_ascii_digit).count();
                if count == 0 || n == 3 && count != 3 {
                    return None;
                }
                let v = s[..count].parse::<u16>().ok()?;
                s = &s[count..];
                t.millis = v * 10u16.pow((3 - (len - s.len())) as u32);
            }
            'A' | 'a' => {
                p.next_if(|v| matches!(v, 'P' | 'p'));
                pm = Some(named(&mut s, [(0, l.am_text()), (1, l.pm_text())].into_iter())? == 1);
            }
            't' => {
                // In winter and in summer.
                let own = [0., 182.].into_iter().filter(|_| MAC).filter_map(|days| {
                    let ms = Clock.now_ms().ok()? + days * 86_400_000.;
                    let (offset, abbr) = Clock.utc_offset_ms(ms);
                    zone_names(l, ms, (offset / 60000.) as i16, &abbr)
                });
                let own: Vec<String> = own.flat_map(|(a, b)| [a, b]).map(|n| ascii(l, &n)).collect();
                let signed = s.strip_prefix("UTC").unwrap_or(s);
                if signed.starts_with(['+', '-']) {
                    let sign = if signed.starts_with('-') { -1 } else { 1 };
                    s = &signed[1..];
                    let h = digits(&mut s, 2, 2)?;
                    if n == 2 && s.starts_with(':') || n == 3 && !s.starts_with(':') {
                        return None;
                    }
                    s = s.strip_prefix(':').unwrap_or(s);
                    offset = Some(sign * (i32::from(h) * 60 + i32::from(digits(&mut s, 2, 2)?)));
                } else if let Some(rest) = s.strip_prefix("UTC").or_else(|| s.strip_prefix('Z')) {
                    offset = Some(0);
                    s = rest;
                } else if n == 4 && s.starts_with(l.utc_name()) {
                    s = &s[l.utc_name().len()..];
                    offset = Some(0);
                } else if let Some(name) = own.iter().filter(|n| s.starts_with(n.as_str())).max_by_key(|n| n.len()) {
                    s = &s[name.len()..];
                } else {
                    s = s.trim_start_matches(char::is_alphabetic);
                }
            }
            _ => return None,
        }
    }
    // A leap second is one for UtcDateTime, but not for Qt.
    if !s.is_empty() || t.second > 59 {
        return None;
    }
    if let Some(pm) = pm {
        if !(1..=12).contains(&t.hour) {
            return None;
        }
        t.hour = t.hour % 12 + 12 * u8::from(pm);
    }
    let dt = UtcDateTime::new(date.year, date.month, date.day, t.hour, t.minute, t.second, 0).ok()?;
    if weekday.is_some_and(|d| d != dt.week_day()) {
        return None;
    }
    let ms = dt.unix_time() as f64 * 1000. + f64::from(t.millis);
    Some(offset.map_or_else(|| crate::date::local_to_utc(ms), |n| ms - f64::from(n) * 60000.))
}

pub(crate) fn writer<'a>(
    ctx: &mut psychoscript::HostCtx<'a>,
    obj: &crate::Obj,
    slot: crate::Slot,
) -> psychoscript::Val<'a> {
    // A direct setter and its property read have the same expression position.
    // Once assigned to a JS variable the Date is a detached copy.
    let read = ctx.site(0);
    let weak = obj.downgrade();
    ctx.local_fn("setDate", move |ctx, args| {
        if ctx.site(0) != read {
            return Ok(psychoscript::Val::undefined());
        }
        if let Some(o) = weak.upgrade()
            && let Some(ms) = args.get(0).as_f64()
        {
            ctx.with_reentry(|| o.assign(slot, Value::Date(ms))).map_err(|e| o.engine().js().throw(ctx, &e))?;
        }
        Ok(psychoscript::Val::undefined())
    })
    .expect("date writeback")
}

#[test]
fn remembered_offset_stops_at_each_transition() {
    use tz::timezone::Transition;
    let zone = TimeZone::new(
        vec![Transition::new(-100, 1), Transition::new(0, 0), Transition::new(100, 1)],
        vec![LocalTimeType::utc(), LocalTimeType::with_ut_offset(3600).unwrap()],
        vec![],
        None,
    )
    .unwrap();
    let mut rules = Rules { zone, interval: None, name: String::new(), checked: Instant::now(), tz: None, local: None };
    for second in [-200, -101, -100, -1, 0, 99, 100, 0, -1, -101] {
        let expected = rules.zone.find_local_time_type(second).ok().copied();
        assert_eq!(rules.at(second), expected);
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn windows_knows_zones() {
        let zone = bundled("America/New_York").expect("its rules");
        let at = |s| {
            let t = zone.find_local_time_type(s).expect("a time");
            (t.ut_offset(), t.time_zone_designation().to_owned())
        };
        assert_eq!((at(1_782_907_200), at(1_767_268_800)), ((-14400, "EDT".into()), (-18000, "EST".into())));
        // Far beyond the changes that are listed.
        assert_eq!(at(4_118_083_200), (-14400, "EDT".into()));
        assert!(system(system_name().as_deref()).is_some(), "that of this computer: {:?}", system_name());
    }
}

#[test]
fn explicit_zone_skips_localtime_probes() {
    let mut checks = 0;
    let mut rules = None;
    let mut check = |tz: Option<&str>, name: &str| {
        check_zone(&mut rules, tz.map(str::to_owned), || {
            checks += 1;
            (None, Some(name.to_owned()))
        });
        rules.as_ref().unwrap().name.clone()
    };
    for _ in 0..60 {
        assert_eq!(check(Some("UTC0"), "America/New_York"), "UTC0");
    }
    assert_eq!(check(None, "America/New_York"), "America/New_York");
    assert_eq!(check(None, "Europe/Paris"), "Europe/Paris");
    check(Some(""), "Europe/Paris");
    check(Some(""), "Europe/Paris");
    check(Some("localtime"), "Europe/Paris");
    assert_eq!(checks, 5);
}
