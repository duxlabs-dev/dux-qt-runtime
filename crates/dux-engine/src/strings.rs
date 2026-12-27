//! Qt Quick strings. Pass the host locale and local civil time explicitly.
//! The tables are generated offline by dux-quick/tests/data/strings.py.
//! Unicode data license in dux-quick/tools/icu/LICENSE-Unicode.
use core::fmt::{self, Write};

#[derive(Clone, Copy, Debug)]
pub enum Width {
    Long,
    Short,
    Narrow,
}
#[derive(Clone, Copy, Debug)]
pub enum Format<'a> {
    Pattern(&'a str),
    Locale(Width),
    /// Bare numeric second argument of Qt.formatDate* (Qt.DateFormat).
    Numeric(u8),
}
#[derive(Clone, Copy, Debug)]
pub struct Date {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}
#[derive(Clone, Copy, Default, Debug)]
pub struct Time {
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub millis: u16,
}
#[derive(Clone, Copy, Debug)]
pub struct Zone<'a> {
    pub minutes_east: i16,
    pub abbreviation: &'a str,
    pub long_name: &'a str,
}
impl Zone<'_> {
    pub const UTC: Self = Self { minutes_east: 0, abbreviation: "UTC", long_name: "" };
}
impl Date {
    fn weekday(self) -> Option<u8> {
        let m = self.month;
        let mut y = i64::from(self.year);
        if y == 0 {
            return None;
        }
        if y < 0 {
            y += 1
        }
        let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
        let days = match m {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 => 28 + u8::from(leap),
            _ => return None,
        };
        if self.day == 0 || self.day > days {
            return None;
        }
        if m < 3 {
            y -= 1
        }
        Some(
            (y + y.div_euclid(4) - y.div_euclid(100)
                + y.div_euclid(400)
                + [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4][m as usize - 1]
                + i64::from(self.day))
            .rem_euclid(7) as u8,
        )
    }
}

/// Resolve once per locale change. Byte offsets keep the hot field reads constant time.
#[derive(Clone)]
pub struct Locale {
    data: &'static str,
    starts: [u16; 140],
    digits: Option<char>,
    system: Option<&'static Patterns>,
}

/// How the system writes dates and times where it has ways of its own.
#[derive(Debug, PartialEq)]
pub(crate) struct Patterns {
    /// Of dates, times and both, each long, short and narrow.
    all: [String; 9],
    /// The long one of a time without a date.
    time: String,
}

impl Patterns {
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn new(date: [String; 2], time: [String; 2]) -> Self {
        let both = [0, 1].map(|i| format!("{} {}", date[i], time[i]));
        let three = |[long, short]: [String; 2]| [long, short.clone(), short];
        // Without a date the offset is unknown, but not the zone's name.
        let alone = time[0].replace("tt", "t");
        let [d, t, b] = [three(date), three(time), three(both)];
        let mut all = d.into_iter().chain(t).chain(b);
        Self { all: std::array::from_fn(|_| all.next().unwrap()), time: alone }
    }
}

impl Locale {
    pub fn new(name: &str) -> Self {
        const INDEX: &[(&str, usize)] = include!("locale_index.in");
        let lookup = |key: &str| INDEX.binary_search_by_key(&key, |x| x.0).ok().map(|i| INDEX[i].1);
        let mut buf = [0; 32];
        let raw = name.split(['.', '@']).next().unwrap_or("");
        let key = if raw.is_ascii() && raw.len() <= buf.len() {
            for (b, c) in buf.iter_mut().zip(raw.bytes()) {
                *b = if c == b'-' { b'_' } else { c.to_ascii_lowercase() }
            }
            str::from_utf8(&buf[..raw.len()]).unwrap()
        } else {
            ""
        };
        let offset = lookup(key).or_else(|| lookup(key.split('_').next()?)).unwrap_or(0);
        let data = include_str!("locales.tsv")[offset..].lines().next().unwrap();
        let mut starts = [0; 140];
        for (slot, (start, _)) in starts[1..].iter_mut().zip(data.match_indices('\t')) {
            *slot = (start + 1) as u16
        }
        Self { data, starts, digits: None, system: None }
    }
    fn field(&self, i: usize) -> &'static str {
        &self.data[self.starts[i] as usize..self.starts[i + 1] as usize - 1]
    }
    pub(crate) fn utc_name(&self) -> &'static str {
        self.field(11)
    }
    pub fn name(&self) -> &'static str {
        self.field(0)
    }
    pub fn native_language_name(&self) -> &'static str {
        self.field(1)
    }
    pub fn native_territory_name(&self) -> &'static str {
        self.field(2)
    }
    pub fn decimal_point(&self) -> &'static str {
        self.field(3)
    }
    pub fn group_separator(&self) -> &'static str {
        self.field(4)
    }
    pub(crate) fn set_digits(&mut self, numbers: &Self) {
        self.digits = Some(numbers.zero_digit());
    }
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn set_patterns(&mut self, p: &'static Patterns) {
        self.system = Some(p);
    }
    /// Of dates 0, times 1 or both 2.
    fn pattern(&self, kind: usize, w: Width) -> &'static str {
        let i = kind * 3 + w as usize;
        self.system.map_or_else(|| self.field(16 + i), |p| &p.all[i])
    }
    pub fn zero_digit(&self) -> char {
        self.digits.unwrap_or_else(|| self.field(5).chars().next().unwrap_or('0'))
    }
    pub fn negative_sign(&self) -> &'static str {
        self.field(6)
    }
    pub fn positive_sign(&self) -> &'static str {
        self.field(7)
    }
    pub fn am_text(&self) -> &'static str {
        self.field(8)
    }
    pub fn pm_text(&self) -> &'static str {
        self.field(9)
    }
    /// QML numbering, Sunday = 0.
    pub fn first_day_of_week(&self) -> u8 {
        self.field(10).as_bytes()[0] - b'0'
    }
    pub fn right_to_left(&self) -> bool {
        self.field(12) == "1"
    }
    pub fn weekdays(&self) -> impl Iterator<Item = u8> {
        self.field(13).bytes().map(|c| c - b'0')
    }
    /// QML month index, January = 0.
    pub fn month_name(&self, month: u8, width: Width, standalone: bool) -> &'static str {
        if month > 11 {
            return "";
        }
        self.field(if standalone { 82 } else { 25 } + width as usize * 12 + month as usize)
    }
    pub fn day_name(&self, day: u8, width: Width, standalone: bool) -> &'static str {
        if day > 6 {
            return "";
        }
        self.field(if standalone { 118 } else { 61 } + width as usize * 7 + (day as usize + 6) % 7)
    }
    pub fn date_format(&self, w: Width) -> &'static str {
        self.pattern(0, w)
    }
    pub fn time_format(&self, w: Width) -> &'static str {
        self.pattern(1, w)
    }
    pub fn datetime_format(&self, w: Width) -> &'static str {
        self.pattern(2, w)
    }
    fn digit(&self, x: u8) -> char {
        char::from_u32(self.zero_digit() as u32 + x as u32).unwrap_or('?')
    }
    /// Append Number.toLocaleString(locale, 'f', precision). Supports 0..=255 places.
    pub fn fixed(&self, out: &mut String, x: f64, precision: u8) {
        if x.is_nan() {
            out.push_str("nan");
            return;
        }
        if x < 0. {
            out.push_str(self.negative_sign())
        }
        if x.is_infinite() {
            out.push_str("inf");
            return;
        }
        let x = x.abs();
        let mut buf = Buffer::default();
        write!(&mut buf, "{:.*}", precision as usize, x).unwrap();
        // The exact half cases where Rust rounds down to even have x*2^p = 2k+1/2.
        // Multiplying by 5^p preserves this residue modulo 2. Rust promises no exact result of powi.
        let power_of_two = f64::from_bits((1023 + u64::from(precision)) << 52);
        if (x * power_of_two) % 2. == 0.5 {
            buf.bytes[buf.len - 1] += 1
        }
        let n = buf.len - precision as usize - usize::from(precision > 0);
        let step = self.field(14).parse::<usize>().unwrap();
        let group = step != 0 && n >= self.field(15).parse::<usize>().unwrap();
        for (i, &b) in buf.bytes[..buf.len].iter().enumerate() {
            if group && i > 0 && i + 3 <= n && (n - i - 3).is_multiple_of(step) {
                out.push_str(self.group_separator())
            }
            if b == b'.' { out.push_str(self.decimal_point()) } else { out.push(self.digit(b - b'0')) }
        }
    }
    fn integer(&self, out: &mut String, x: u32, width: usize) {
        let mut digits = [0; 10];
        let mut i = digits.len();
        let mut x = x;
        loop {
            i -= 1;
            digits[i] = (x % 10) as u8;
            x /= 10;
            if x == 0 {
                break;
            }
        }
        for &d in &digits[i.min(10 - width)..] {
            out.push(self.digit(d))
        }
    }
    /// Append Qt.formatDate, Qt.formatTime or Qt.formatDateTime according to the parts supplied.
    pub fn format(&self, out: &mut String, date: Option<Date>, time: Option<Time>, zone: Zone<'_>, format: Format<'_>) {
        let day = date.and_then(Date::weekday);
        if date.is_some() != day.is_some()
            || time.is_some_and(|t| t.hour > 23 || t.minute > 59 || t.second > 59 || t.millis > 999)
        {
            return;
        }
        let kind = match (date, time) {
            (Some(_), None) => 0,
            (None, Some(_)) => 1,
            (Some(_), Some(_)) => 2,
            _ => return,
        };
        let mut pattern = match format {
            Format::Pattern(p) => p,
            Format::Locale(Width::Long) if kind == 1 && self.system.is_some() => &self.system.unwrap().time,
            Format::Locale(w) => self.pattern(kind, w),
            Format::Numeric(n) => {
                let p = match n {
                    0 => ["ddd MMM d yyyy", "HH:mm:ss", "ddd MMM d HH:mm:ss yyyy"],
                    1 => ["yyyy-MM-dd", "HH:mm:ss", "yyyy-MM-dd'T'HH:mm:ss"],
                    8 => ["dd MMM yyyy", "HH:mm:ss", "dd MMM yyyy HH:mm:ss tt"],
                    9 => ["yyyy-MM-dd", "HH:mm:ss.zzz", "yyyy-MM-dd'T'HH:mm:ss.zzz"],
                    _ => return,
                };
                return Self::new("C").format(out, date, time, zone, Format::Pattern(p[kind]));
            }
        };
        let twelve = pattern.split('\'').step_by(2).any(|s| s.contains(['a', 'A']));
        let mut quoted = false;
        while let Some(c) = pattern.chars().next() {
            pattern = &pattern[c.len_utf8()..];
            if c == '\'' {
                if let Some(rest) = pattern.strip_prefix(c) {
                    out.push(c);
                    pattern = rest
                } else {
                    quoted = !quoted
                }
                continue;
            }
            if quoted || !c.is_ascii() {
                out.push(c);
                continue;
            }
            let limit = match c {
                'd' | 'M' | 'y' | 't' => 4,
                'z' => 3,
                _ => 2,
            };
            let mut n = 1 + pattern.bytes().take(limit - 1).take_while(|&b| b == c as u8).count();
            if c == 'y' && n == 3 {
                n = 2
            }
            if let Some(d) = date {
                match c {
                    'y' if n >= 2 => {
                        if d.year < 0 {
                            out.push_str(self.negative_sign())
                        }
                        let y = d.year.unsigned_abs();
                        self.integer(out, if n == 2 { y % 100 } else { y }, n)
                    }
                    'd' | 'M' if n >= 3 => {
                        let w = if n == 3 { Width::Short } else { Width::Long };
                        out.push_str(if c == 'd' {
                            self.day_name(day.unwrap(), w, false)
                        } else {
                            self.month_name(d.month - 1, w, false)
                        })
                    }
                    'd' | 'M' => self.integer(out, if c == 'd' { d.day } else { d.month } as u32, n),
                    _ => n = 0,
                }
                if n > 0 {
                    pattern = &pattern[n - 1..];
                    continue;
                }
                n = 1 + pattern.bytes().take(limit - 1).take_while(|&b| b == c as u8).count();
            }
            if let Some(t) = time {
                match c {
                    'h' | 'H' | 'm' | 's' => {
                        let v = match c {
                            'h' if twelve => (t.hour + 11) % 12 + 1,
                            'm' => t.minute,
                            's' => t.second,
                            _ => t.hour,
                        };
                        self.integer(out, v.into(), n)
                    }
                    'z' => {
                        let (mut v, mut pad) = (t.millis, 3);
                        if n < 3 {
                            while pad > 1 && v % 10 == 0 {
                                v /= 10;
                                pad -= 1
                            }
                        }
                        self.integer(out, v.into(), pad)
                    }
                    'a' | 'A' => {
                        let s = if t.hour < 12 { self.am_text() } else { self.pm_text() };
                        let mixed = pattern.starts_with(if c == 'a' { 'P' } else { 'p' });
                        n = 1 + usize::from(pattern.starts_with(['p', 'P']));
                        if mixed {
                            out.push_str(s)
                        } else if c == 'a' {
                            out.extend(s.chars().flat_map(char::to_lowercase))
                        } else {
                            out.extend(s.chars().flat_map(char::to_uppercase))
                        }
                    }
                    't' => match n {
                        1 => out.push_str(zone.abbreviation),
                        4 => out.push_str(if zone.long_name.is_empty() && zone.minutes_east == 0 {
                            self.utc_name()
                        } else {
                            zone.long_name
                        }),
                        _ => {
                            let m = zone.minutes_east.unsigned_abs();
                            write!(
                                out,
                                "{}{:02}{}{:02}",
                                if zone.minutes_east < 0 { '-' } else { '+' },
                                m / 60,
                                if n == 3 { ":" } else { "" },
                                m % 60
                            )
                            .unwrap()
                        }
                    },
                    _ => {
                        out.push(c);
                        continue;
                    }
                }
                pattern = &pattern[n - 1..]
            } else {
                out.push(c)
            }
        }
    }
}
struct Buffer {
    bytes: [u8; 576],
    len: usize,
}
impl Default for Buffer {
    fn default() -> Self {
        Self { bytes: [0; 576], len: 0 }
    }
}
impl Write for Buffer {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.bytes[self.len..self.len + s.len()].copy_from_slice(s.as_bytes());
        self.len += s.len();
        Ok(())
    }
}

pub(crate) fn placeholders(s: &str) -> impl Iterator<Item = (usize, usize, u8, bool)> + '_ {
    s.match_indices('%').filter_map(move |(i, _)| {
        let tail = &s[i + 1..];
        let localized = tail.starts_with('L');
        let start = i + 1 + usize::from(localized);
        let digits = s[start..].bytes().take(2).take_while(u8::is_ascii_digit).count();
        Some((i, start + digits, s[start..start + digits].parse().ok()?, localized))
    })
}
/// Puts the values in all at once, the first for the lowest number. Also gives how many were left.
pub(crate) fn arg_all(template: &str, values: &[String]) -> (String, usize) {
    let mut numbers: Vec<_> = placeholders(template).map(|p| p.2).collect();
    numbers.sort_unstable();
    numbers.dedup();
    let (mut out, mut cursor) = (String::new(), 0);
    for (start, end, number, _) in placeholders(template) {
        if let Some(value) = numbers.iter().position(|n| *n == number).and_then(|i| values.get(i)) {
            out.push_str(&template[cursor..start]);
            out.push_str(value);
            cursor = end;
        }
    }
    out.push_str(&template[cursor..]);
    (out, values.len().saturating_sub(numbers.len()))
}

/// Append a single String.arg substitution. Supply a localized spelling for %L markers.
pub fn arg(out: &mut String, template: &str, value: &str, localized: Option<&str>) {
    let min = placeholders(template).map(|p| p.2).min();
    let mut cursor = 0;
    for (start, end, index, local) in placeholders(template) {
        if Some(index) == min {
            out.push_str(&template[cursor..start]);
            out.push_str(if local { localized.unwrap_or(value) } else { value });
            cursor = end;
        }
    }
    out.push_str(&template[cursor..])
}

/// A number as C's `%g` prints it.
pub(crate) fn six_digits(n: f64) -> String {
    let mut out = String::new();
    arg_real(&mut out, "%1", n, str::to_owned);
    out
}

/// QML's real overload uses six significant digits. Integer arguments instead
/// use their ordinary decimal spelling with `arg`.
pub fn arg_real(out: &mut String, template: &str, x: f64, localized: impl Fn(&str) -> String) {
    let special = if x == 0. {
        Some("0")
    } else if x.is_nan() {
        Some("nan")
    } else if x == f64::INFINITY {
        Some("inf")
    } else if x == f64::NEG_INFINITY {
        Some("-inf")
    } else {
        None
    };
    if let Some(s) = special {
        return arg(out, template, s, Some(&localized(s)));
    }
    let mut raw = Buffer::default();
    write!(raw, "{:.40e}", x.abs()).unwrap();
    let (mantissa, exponent) = str::from_utf8(&raw.bytes[..raw.len]).unwrap().split_once('e').unwrap();
    let mut power = exponent.parse::<i32>().unwrap();
    let mut digits = [0u8; 6];
    let mut input = mantissa.bytes().filter(u8::is_ascii_digit);
    for digit in &mut digits {
        *digit = input.next().unwrap() - b'0'
    }
    if input.next().unwrap() >= b'5' {
        for i in (0..6).rev() {
            if digits[i] < 9 {
                digits[i] += 1;
                break;
            }
            digits[i] = 0;
            if i == 0 {
                digits[0] = 1;
                power += 1
            }
        }
    }
    let mut value = Buffer::default();
    if x < 0. {
        value.write_char('-').unwrap()
    }
    let scientific = !(-4..6).contains(&power);
    let point = if scientific { 1 } else { power + 1 };
    let end = digits.iter().rposition(|d| *d != 0).unwrap() as i32 + 1;
    for i in (point - 1).min(0)..end.max(point) {
        if i == point {
            value.write_char('.').unwrap()
        }
        let d = digits.get(i as usize).copied().unwrap_or(0);
        value.write_char((b'0' + d) as char).unwrap()
    }
    if scientific {
        write!(value, "e{power:+03}").unwrap()
    }
    let value = str::from_utf8(&value.bytes[..value.len]).unwrap();
    arg(out, template, value, Some(&localized(value)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn qt() {
        let d = Date { year: 2024, month: 3, day: 4 };
        let t = Time { hour: 14, minute: 5, second: 9, millis: 120 };
        let mut out = String::new();
        for line in include_str!("../tests/data/strings.txt").lines() {
            let mut fields = line.split('|');
            let op = fields.next().unwrap();
            let key = fields.next().unwrap();
            let l = Locale::new(key);
            out.clear();
            match op {
                "num" => {
                    l.fixed(&mut out, fields.next().unwrap().parse().unwrap(), fields.next().unwrap().parse().unwrap())
                }
                "date" => {
                    let w =
                        [Width::Long, Width::Short, Width::Narrow][fields.next().unwrap().parse::<usize>().unwrap()];
                    for (date, time) in [(Some(d), None), (None, Some(t)), (Some(d), Some(t))] {
                        out.clear();
                        l.format(&mut out, date, time, Zone::UTC, Format::Locale(w));
                        assert_eq!(out, fields.next().unwrap(), "{line}")
                    }
                    continue;
                }
                "fmt" => l.format(&mut out, Some(d), Some(t), Zone::UTC, Format::Pattern(key)),
                "bare" => l.format(&mut out, Some(d), Some(t), Zone::UTC, Format::Numeric(key.parse().unwrap())),
                "real" => arg_real(&mut out, "%1", key.parse().unwrap(), str::to_owned),
                "arg" => arg(&mut out, key, "X", None),
                _ => panic!(),
            }
            assert_eq!(out, fields.next().unwrap(), "{line}");
        }
    }
    #[test]
    fn names() {
        assert_eq!(Locale::new("en").name(), "en_US");
        assert_eq!(Locale::new("de-de.UTF-8").name(), "de_DE");
        assert_eq!(Locale::new("invalid").name(), "C");
        let index: &[(&str, usize)] = include!("locale_index.in");
        for (alias, _) in index.iter().step_by(if cfg!(miri) { 100 } else { 1 }) {
            let l = Locale::new(alias);
            assert!(!l.day_name(0, Width::Long, true).is_empty());
            let mut s = String::new();
            l.fixed(&mut s, f64::MAX, 255);
            assert!(!s.is_empty())
        }
    }
}
