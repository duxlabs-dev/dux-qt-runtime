//! Locale values and the QML overloads on the standard JavaScript prototypes.
use crate::{
    Engine, Error, Obj, Ty, Value, civil,
    strings::{self, Format, Locale},
};
use psychoscript::{LiteralField, LiteralTemplate, Val};
use std::{cell::RefCell, rc::Rc};

crate::class! {
    pub LOCALE "Locale", mod locale {
        kind: Kind::Abstract("Use Qt.locale()");
        absent: ["objectName"];
        enums {
            "FormatType" { LongFormat=0,ShortFormat=1,NarrowFormat=2 }
            "CurrencySymbolFormat" { CurrencyIsoCode=0,CurrencySymbol=1,CurrencyDisplayName=2 }
            "MeasurementSystem" { MetricSystem=0,ImperialSystem=1,ImperialUSSystem=1,ImperialUKSystem=2 }
            "DayOfWeek" { Sunday=0,Monday=1,Tuesday=2,Wednesday=3,Thursday=4,Friday=5,Saturday=6 }
            "DataSizeFormat" { DataSizeIecFormat=0,DataSizeTraditionalFormat=2,DataSizeSIFormat=3 }
            "NumberOptions" { DefaultNumberOptions=0,OmitGroupSeparator=1,RejectGroupSeparator=2,OmitLeadingZeroInExponent=4,RejectLeadingZeroInExponent=8,IncludeTrailingZeroesAfterDot=16,RejectTrailingZeroesAfterDot=32 }
        }
    }
}

pub fn system() -> String {
    category("LC_MESSAGES")
}

fn category(_key: &str) -> String {
    let env = |key| std::env::var(key).ok().filter(|v| !v.is_empty());
    #[cfg(target_os = "macos")]
    {
        env("AppleLocale")
            .or_else(|| {
                let languages = env("AppleLanguages")?;
                let first = languages.trim_matches(['(', ')']).split(',').next()?.trim().trim_matches('"');
                (!first.is_empty()).then(|| first.to_string())
            })
            .unwrap_or_else(|| objc2_foundation::NSLocale::currentLocale().localeIdentifier().to_string())
    }
    #[cfg(not(target_os = "macos"))]
    {
        ["LC_ALL", _key, "LANG"].into_iter().find_map(env).unwrap_or_else(|| "C".into())
    }
}
// System locales can have different languages for dates, currency and numbers.
// A named locale always uses its own data, even when its name matches LC_MESSAGES.
const SYSTEM: &str = "__qmlSystemLocale";
// Parsing a locale builds offsets for 140 fields. Share only those immutable
// tables, never JS objects, mutable options, or system category overrides.
#[derive(Default)]
struct Locales {
    named: RefCell<Vec<(String, Rc<Locale>)>>,
    /// The system's by category. The environment stays as it is while a program runs.
    #[cfg(not(target_os = "macos"))]
    system: RefCell<Vec<(String, Locale)>>,
}

fn parsed(e: &Engine, name: &str) -> Rc<Locale> {
    let cache = e.provided_or(Locales::default);
    let mut entries = cache.named.borrow_mut();
    if let Some((_, locale)) = entries.iter().find(|(key, _)| key == name) {
        return locale.clone();
    }
    let locale = Rc::new(Locale::new(name));
    if name.len() <= 128 {
        if entries.len() == 8 {
            entries.remove(0);
        }
        entries.push((name.to_owned(), locale.clone()));
    }
    locale
}

pub fn resolve(e: &Engine, r: Option<&crate::js::JsRef>, key: &str) -> Locale {
    if let Some(r) = r
        && !e.js().get(r, SYSTEM).truthy()
    {
        return (*parsed(e, &e.js().get(r, "name").to_string())).clone();
    }
    #[cfg(not(target_os = "macos"))]
    {
        let cache = e.provided_or(Locales::default);
        if let Some((_, l)) = cache.system.borrow().iter().find(|(k, _)| k == key) {
            return l.clone();
        }
        let l = of_system(e, key);
        cache.system.borrow_mut().push((key.to_owned(), l.clone()));
        l
    }
    #[cfg(target_os = "macos")]
    of_system(e, key)
}

fn of_system(e: &Engine, key: &str) -> Locale {
    let mut locale = (*parsed(e, &category(key))).clone();
    if key == "LC_TIME" {
        locale.set_digits(&parsed(e, &category("LC_NUMERIC")));
        #[cfg(target_os = "macos")]
        locale.set_patterns(foundation::patterns(&category(key)));
    }
    locale
}

/// A number of `String.arg` for `%L`, as the system writes it.
fn grouped(e: &Engine, plain: &str) -> String {
    let l = resolve(e, None, "LC_NUMERIC");
    let (Ok(v), false) = (plain.parse::<f64>(), l.name() == "C" || plain.contains(['e', 'n'])) else {
        return plain.into();
    };
    let mut out = String::new();
    l.fixed(&mut out, v, plain.split_once('.').map_or(0, |(_, d)| d.len()) as u8);
    out
}

/// The system's own formats, which the user can change: long dates have no weekday there.
#[cfg(target_os = "macos")]
mod foundation {
    use std::cell::Cell;
    use std::time::{Duration, Instant};

    use objc2_foundation::{NSDateFormatter, NSDateFormatterStyle, NSLocale, NSString};

    use crate::strings::Patterns;

    thread_local! {
        static KNOWN: Cell<Option<(&'static Patterns, Instant)>> = const { Cell::new(None) };
    }

    pub fn patterns(name: &str) -> &'static Patterns {
        let known = KNOWN.get();
        if let Some((p, _)) = known.filter(|(_, at)| at.elapsed() < Duration::from_secs(1)) {
            return p;
        }
        let now = read(name);
        // Kept for good: locales are plain data, and this changes with the user's settings only.
        let p = known.map(|k| k.0).filter(|p| **p == now).unwrap_or_else(|| Box::leak(Box::new(now)));
        KNOWN.set(Some((p, Instant::now())));
        p
    }

    fn read(name: &str) -> Patterns {
        let current = NSLocale::currentLocale();
        let locale = if current.localeIdentifier().to_string() == name {
            current
        } else {
            NSLocale::localeWithLocaleIdentifier(&NSString::from_str(name))
        };
        let format = |date, time| {
            let f = NSDateFormatter::new();
            f.setLocale(Some(&locale));
            f.setDateStyle(date);
            f.setTimeStyle(time);
            pattern(&f.dateFormat().to_string())
        };
        let (no, long, short) =
            (NSDateFormatterStyle::NoStyle, NSDateFormatterStyle::LongStyle, NSDateFormatterStyle::ShortStyle);
        Patterns::new([format(long, no), format(short, no)], [format(no, long), format(no, short)])
    }

    /// Unicode's pattern in the letters of Qt.
    fn pattern(icu: &str) -> String {
        let (mut out, mut rest, mut quoted) = (String::new(), icu, false);
        while let Some(c) = rest.chars().next() {
            let n = rest.chars().take_while(|x| *x == c).count();
            let run = &rest[..n * c.len_utf8()];
            rest = &rest[run.len()..];
            if c == '\'' && n % 2 == 1 {
                quoted = !quoted;
            }
            match c {
                _ if quoted => out.push_str(run),
                'y' | 'u' => out.push_str(if n == 2 { "yy" } else { "yyyy" }),
                'M' | 'L' => out.push_str(&"MMMM"[..n.min(4)]),
                'E' | 'c' | 'e' => out.push_str(if n == 4 { "dddd" } else { "ddd" }),
                'a' | 'b' | 'B' => out.push_str("Ap"),
                'H' | 'k' => out.push_str(&"HH"[..n.min(2)]),
                'h' | 'K' => out.push_str(&"hh"[..n.min(2)]),
                'S' => out.push_str(if n < 3 { "z" } else { "zzz" }),
                'z' | 'Z' | 'v' | 'V' | 'O' | 'x' | 'X' => out.push_str(if n == 4 { "tttt" } else { "tt" }),
                // What Qt has no letter for, as the era.
                'G' => {}
                _ => out.push_str(run),
            }
        }
        out.trim().into()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Recorded with Qt 6.12's `QLocale()` under `-AppleLocale`.
        #[test]
        fn formats_as_qt_has_them() {
            for (name, date, time) in [
                ("en_US", ["MMMM d, yyyy", "M/d/yy"], ["h:mm:ss\u{202f}Ap tt", "h:mm\u{202f}Ap"]),
                ("de_DE", ["d. MMMM yyyy", "dd.MM.yy"], ["HH:mm:ss tt", "HH:mm"]),
                ("en_GB", ["d MMMM yyyy", "dd/MM/yyyy"], ["HH:mm:ss tt", "HH:mm"]),
                ("fr_FR", ["d MMMM yyyy", "dd/MM/yyyy"], ["HH:mm:ss tt", "HH:mm"]),
                ("ja_JP", ["yyyy年M月d日", "yyyy/MM/dd"], ["H:mm:ss tt", "H:mm"]),
                ("pt_BR", ["d 'de' MMMM 'de' yyyy", "dd/MM/yyyy"], ["HH:mm:ss tt", "HH:mm"]),
            ] {
                assert_eq!(read(name), Patterns::new(date.map(String::from), time.map(String::from)), "{name}");
            }
        }
    }
}

fn extra(l: &Locale) -> Vec<&'static str> {
    const DATA: &[(&str, &str)] = include!("locale_extra.in");
    DATA[DATA.binary_search_by_key(&l.name(), |v| v.0).unwrap_or(0)].1.split('\t').collect()
}
/// For ICU. `None` for the C locale.
pub(crate) fn unicode(l: &Locale) -> Option<icu_locale_core::Locale> {
    if l.name() == "C" { None } else { extra(l)[7].parse().ok() }
}
fn num(a: &[Value], i: usize, default: i32) -> i32 {
    a.get(i).filter(|v| !v.is_nullish()).map_or(default, |v| v.number() as i32)
}
fn number(l: &Locale, n: f64, f: &str, p: i32, options: i32) -> String {
    let mut out = String::new();
    let general = f.eq_ignore_ascii_case("g");
    let p = if p < 0 { 6 } else { p.min(255) } as usize;
    // Of the rounded number: 999999.5 with 6 digits is 1e+06.
    let power = || format!("{:.*e}", p.max(1) - 1, n).rsplit_once('e')?.1.parse::<i32>().ok();
    let power = if general { power().unwrap_or(0) } else { 0 };
    let scientific = f.eq_ignore_ascii_case("e") || general && !(-4..p.max(1) as i32).contains(&power);
    let precision =
        if general { (p.max(1) as i32 - 1 - if scientific { 0 } else { power }).clamp(0, 255) as u8 } else { p as u8 };
    if scientific && n.is_finite() {
        let raw = format!("{n:.precision$e}", precision = precision as usize);
        let (mantissa, exp) = raw.split_once('e').unwrap();
        l.fixed(&mut out, mantissa.parse().unwrap(), precision);
        if general && options & 16 == 0 {
            trim(l, &mut out)
        }
        let exp = exp.parse::<i32>().unwrap();
        out.push_str(extra(l)[2]);
        out.push_str(if exp < 0 { l.negative_sign() } else { l.positive_sign() });
        if exp.abs() < 10 && options & 4 == 0 {
            out.push(l.zero_digit())
        }
        l.fixed(&mut out, exp.abs() as f64, 0);
    } else {
        l.fixed(&mut out, n, precision);
        if general && options & 16 == 0 {
            trim(l, &mut out)
        }
    }
    if options & 1 != 0 {
        out = out.replace(l.group_separator(), "")
    }
    if f == "E" || f == "G" { out.to_uppercase() } else { out.to_lowercase() }
}
fn trim(l: &Locale, s: &mut String) {
    if s.contains(l.decimal_point()) {
        while s.ends_with(l.zero_digit()) {
            s.pop();
        }
        if s.ends_with(l.decimal_point()) {
            s.truncate(s.len() - l.decimal_point().len())
        }
    }
}
fn parse_number(l: &Locale, s: &str, options: i32) -> Option<f64> {
    let s = civil::ascii(l, s.trim())
        .replace(l.negative_sign(), "-")
        .replace(l.positive_sign(), "+")
        .replace(extra(l)[2], "e");
    if s.contains(l.group_separator()) {
        let parts: Vec<_> =
            s.trim_start_matches(['-', '+']).split(l.decimal_point()).next()?.split(l.group_separator()).collect();
        if options & 2 != 0
            || parts[0].is_empty()
            || parts[0].len() > 3
            || parts.last()?.len() != 3
            || parts.iter().skip(1).any(|p| !(2..=3).contains(&p.len()))
        {
            return None;
        }
    }
    let s = s.replace(l.group_separator(), "");
    if l.decimal_point() != "." && s.contains('.') {
        return None;
    }
    s.replace(l.decimal_point(), ".").parse().ok()
}
fn currency(l: &Locale, n: f64, symbol: Option<&Value>) -> String {
    let x = extra(l);
    let symbol = symbol.and_then(Value::as_str).map_or(x[4], |s| s.as_ref());
    let mut out = String::new();
    l.fixed(&mut out, n.abs(), x[8].parse().unwrap_or(2));
    x[9 + usize::from(n < 0.)].replace('#', &out).replace('@', symbol)
}
fn size(l: &Locale, a: &[Value]) -> String {
    let mut n = a.first().map_or(0., Value::number).trunc();
    let style = num(a, 2, 0);
    let base = if style & 1 == 1 { 1000. } else { 1024. };
    let mut i = 0;
    while n.abs() >= base && i < 6 {
        i += 1;
        n /= base;
    }
    let mut out = String::new();
    l.fixed(&mut out, n, num(a, 1, 2).clamp(0, 3 * i as i32) as u8);
    out.push_str(extra(l)[if style & 2 == 0 { 11 + i } else { 18 + i }]);
    out
}
fn format(l: &Locale, kind: u8, ms: f64, f: Option<&Value>) -> Value {
    let fmt = f.and_then(Value::as_str).map_or_else(|| Format::Locale(civil::width(f)), |s| Format::Pattern(s));
    Value::str(civil::format(l, kind, ms, fmt))
}
fn method(e: &Engine, l: &Locale, name: &str, a: &[Value], options: i32) -> Value {
    let i = u8::try_from(num(a, 0, -1)).unwrap_or(255);
    let stand = name.starts_with("standalone");
    let w = civil::width(a.get(1));
    let first = civil::width(a.first());
    Value::str(match name {
        "monthName" | "standaloneMonthName" => l.month_name(i, w, stand),
        "dayName" | "standaloneDayName" => l.day_name(if i == 7 { 0 } else { i }, w, stand),
        "dateFormat" => l.date_format(first),
        "timeFormat" => l.time_format(first),
        "dateTimeFormat" => l.datetime_format(first),
        "currencySymbol" => extra(l)[3 + num(a, 0, 1).clamp(0, 2) as usize],
        "createSeparatedList" => {
            let Some(Value::Js(r)) = a.first() else { return Value::str("") };
            let Some(Value::Array(v)) = e.js().unpack(r, Ty::Array) else { return Value::str("") };
            let x = extra(l);
            let mut out = String::new();
            for (i, item) in v.iter().enumerate() {
                if i > 0 {
                    let sep = if v.len() == 2 {
                        x[26].strip_prefix("{0}").and_then(|s| s.strip_suffix("{1}"))
                    } else if i == v.len() - 1 {
                        x[27].split_once("{1}").and_then(|(_, s)| s.strip_suffix("{2}"))
                    } else {
                        x[28].split_once("{1}").and_then(|(_, s)| s.split_once("{2}").map(|(s, _)| s))
                    };
                    out.push_str(sep.unwrap_or(", "));
                }
                out.push_str(&item.to_string());
            }
            return Value::str(out);
        }
        "formattedDataSize" => return Value::str(size(l, a)),
        "toString" => match a.first() {
            Some(Value::Js(r)) => {
                if let Some(Value::Date(ms)) = e.js().unpack(r, Ty::Date) {
                    return format(l, 2, ms, a.get(1));
                } else {
                    ""
                }
            }
            Some(Value::Number(n)) if a.len() == 1 && n.fract() == 0. && n.abs() <= i32::MAX as f64 => {
                return Value::str(number(l, *n, "f", 0, options));
            }
            Some(Value::Number(n)) => {
                return Value::str(number(
                    l,
                    *n,
                    a.get(1).and_then(Value::as_str).map_or("g", |s| s),
                    num(a, 2, 6),
                    options,
                ));
            }
            _ => extra(l)[25],
        },
        _ => return Value::Undefined,
    })
}
type Field = (&'static str, Value);

struct Fields {
    locales: [&'static str; 4],
    values: Vec<Field>,
}

#[derive(Default)]
struct Records {
    last: RefCell<Option<Rc<Fields>>>,
    shapes: [std::cell::OnceCell<Option<LiteralTemplate>>; 2],
}

impl Records {
    // Only the data for the fields. Methods still take the current time
    // patterns and monetary locale and arrays are fresh on every conversion.
    fn fields(&self, l: &Locale, time: &Locale, numeric: &Locale, measurement: &Locale) -> Rc<Fields> {
        let locales = [l.name(), time.name(), numeric.name(), measurement.name()];
        let mut last = self.last.borrow_mut();
        if let Some(fields) = &*last
            && fields.locales == locales
        {
            return fields.clone();
        }
        let x = extra(l);
        let number_fields = extra(numeric);
        let mut fields = vec![
            (SYSTEM, 1.into()),
            ("name", Value::str(l.name())),
            ("nativeLanguageName", Value::str(l.native_language_name())),
            ("nativeCountryName", Value::str(l.native_territory_name())),
            ("nativeTerritoryName", Value::str(l.native_territory_name())),
            ("decimalPoint", Value::str(numeric.decimal_point())),
            ("groupSeparator", Value::str(numeric.group_separator())),
            ("negativeSign", Value::str(numeric.negative_sign())),
            ("positiveSign", Value::str(numeric.positive_sign())),
            ("zeroDigit", Value::str(numeric.zero_digit().to_string())),
            ("amText", Value::str(time.am_text())),
            ("pmText", Value::str(time.pm_text())),
            ("firstDayOfWeek", i32::from(time.first_day_of_week()).into()),
            ("textDirection", i32::from(l.right_to_left()).into()),
            ("weekDays", Value::from(time.weekdays().map(|d| Value::from(i32::from(d))).collect::<Vec<_>>())),
            ("measurementSystem", extra(measurement)[0].parse::<i32>().unwrap_or_default().into()),
            ("percent", Value::str(number_fields[1])),
            ("exponential", Value::str(number_fields[2])),
            ("uiLanguages", Value::from(x[6].split(',').map(Value::str).collect::<Vec<_>>())),
            ("numberOptions", i32::from(numeric.name() == "C").into()),
        ];
        fields.extend(
            [
                "monthName",
                "standaloneMonthName",
                "dayName",
                "standaloneDayName",
                "dateFormat",
                "timeFormat",
                "dateTimeFormat",
                "currencySymbol",
                "formattedDataSize",
                "createSeparatedList",
                "toString",
            ]
            .map(|name| (name, Value::Undefined)),
        );
        let fields = Rc::new(Fields { locales, values: fields });
        *last = Some(fields.clone());
        fields
    }
}

/// Whether an object is one that `Qt.locale` gave.
pub fn is(e: &Engine, r: &crate::js::JsRef) -> bool {
    matches!(e.js().get(r, "firstDayOfWeek"), Value::Number(_))
}

/// `Number(n).toLocaleString(locale, "f", decimals)`, with the system's locale for none.
pub fn number_text(e: &Engine, locale: &Value, n: &Value, decimals: usize) -> String {
    let a = [locale.clone(), "f".into(), decimals.into()];
    let a = if matches!(locale, Value::Js(_)) { &a } else { &a[1..] };
    invoke(e, "number", Value::Number(e.js().number(n)), a).unwrap_or_default().to_string()
}

/// `Number.fromLocaleString(locale, text)`.
pub fn read_number(e: &Engine, locale: &Value, text: &Value) -> Result<Value, Error> {
    let a = [locale.clone(), Value::String(e.js().text(text))];
    invoke(e, "parseNumber", Value::Undefined, if matches!(locale, Value::Js(_)) { &a } else { &a[1..] })
}

pub fn make(o: &Obj, a: &[Value]) -> Result<Value, Error> {
    let e = o.engine();
    let named = a.first().and_then(Value::as_str);
    let select = |key| match named {
        Some(v) => parsed(e, v),
        None if key == "LC_TIME" => Rc::new(resolve(e, None, key)),
        None => parsed(e, &category(key)),
    };
    let l = select("LC_MESSAGES");
    let time = select("LC_TIME");
    let numeric = select("LC_NUMERIC");
    let monetary = select("LC_MONETARY");
    let measurement = select("LC_MEASUREMENT");
    let records = e.provided_or(Records::default);
    let values = records.fields(&l, &time, &numeric, &measurement);
    let system = named.is_none();
    let fields = &values.values[usize::from(!system)..];
    let js = e.js();
    Ok(js.with(|ctx| {
        let value = |ctx: &mut _, field: &Field| {
            let (name, v) = (field.0, &field.1);
            if !matches!(v, Value::Undefined) {
                return js.to_js(ctx, v);
            }
            let weak = e.downgrade();
            let l = match name {
                "currencySymbol" => &monetary,
                "formattedDataSize" => &numeric,
                "toString" | "createSeparatedList" => &l,
                _ => &time,
            }
            .clone();
            let numbers = (name == "toString").then(|| numeric.clone());
            let dates = (name == "toString").then(|| time.clone());
            ctx.local_fn(name, move |ctx, args| {
                let Some(e) = weak.upgrade() else { return Ok(Val::undefined()) };
                let js = e.js();
                let a: Vec<_> = (0..args.len()).map(|i| js.from_js(ctx, args.get(i))).collect();
                // Only number formatting takes options. Other methods also
                // work detached, when the call has no receiver.
                let options = if numbers.is_some() && matches!(a.first(), Some(Value::Number(_))) {
                    ctx.get(args.this(), "numberOptions")?.as_f64().unwrap_or_default() as i32
                } else {
                    0
                };
                let locale = match a.first() {
                    Some(Value::Number(_)) => numbers.as_ref(),
                    Some(Value::Js(_)) => dates.as_ref(),
                    _ => None,
                }
                .unwrap_or(&l);
                let v = ctx.with_reentry(|| method(&e, locale, name, &a, options));
                Ok(js.to_js(ctx, &v))
            })
            .expect("locale method")
        };
        if let Some(ids) = e.provided::<DateMethods>()
            && let (Some(obj), Some(define)) = (ids.object, ids.define)
            && ctx.pristine_record_writes(obj, define)
            && let Some(shape) = records.shapes[system as usize].get_or_init(|| {
                let keys: Vec<_> = fields.iter().map(|f| f.0).collect();
                ctx.record_template(&keys, usize::from(system))
            })
            && let Some(obj) = ctx.instantiate_literal(shape, fields, |ctx, field| match field.1.as_str() {
                Some(s) => LiteralField::Text(s),
                None => LiteralField::Value(value(ctx, field)),
            })
        {
            return js.from_js(ctx, obj);
        }
        let obj = ctx.object();
        if named.is_none() {
            let descriptor = ctx.object();
            let key = ctx.string(SYSTEM);
            let _ = ctx.set(descriptor, "value", Val::num(1.));
            let _ = ctx
                .get_global("Object")
                .and_then(|o| ctx.get(o, "defineProperty"))
                .and_then(|f| ctx.call(f, Val::undefined(), &[obj, key, descriptor]));
        }
        for field in &values.values[1..] {
            let v = value(ctx, field);
            let _ = ctx.set(obj, field.0, v);
        }
        js.from_js(ctx, obj)
    }))
}
fn is_turkic(tag: &str) -> bool {
    let lang = tag.split(['-', '_', '.']).next().unwrap_or_default();
    lang.eq_ignore_ascii_case("tr") || lang.eq_ignore_ascii_case("az")
}

// Unicode SpecialCasing: After_I and Before_Dot stop at a starter or another
// mark above. Preserve intervening marks and the original normalization form.
fn turkic_lower(s: &str) -> String {
    use unicode_normalization::char::canonical_combining_class;
    let mut mapped = String::with_capacity(s.len());
    let mut capital_i = None;
    for ch in s.chars() {
        if ch == '\u{307}'
            && let Some(at) = capital_i.take()
        {
            mapped.replace_range(at..at + 'ı'.len_utf8(), "i");
            continue;
        }
        if matches!(canonical_combining_class(ch), 0 | 230) {
            capital_i = (ch == 'I').then_some(mapped.len());
        }
        mapped.push(match ch {
            'I' => 'ı',
            'İ' => 'i',
            _ => ch,
        });
    }
    mapped.to_lowercase()
}

fn invoke(e: &Engine, name: &str, this: Value, a: &[Value]) -> Result<Value, Error> {
    if matches!(name, "toLocaleLowerCase" | "toLocaleUpperCase") {
        let locale = match a.first() {
            Some(Value::Js(r)) => e.js().get(r, "0"),
            Some(v) => v.clone(),
            None => Value::Undefined,
        };
        // Searches call this for every row. The system's language stays as it is while a program runs.
        static SYSTEM: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let turkic = match locale {
            Value::String(tag) => is_turkic(&tag),
            _ => *SYSTEM.get_or_init(|| is_turkic(&category("LC_CTYPE"))),
        };
        let s = e.js().text(&this);
        return Ok(Value::str(match (name, turkic) {
            ("toLocaleLowerCase", true) => turkic_lower(&s),
            ("toLocaleLowerCase", false) => s.to_lowercase(),
            (_, true) => s.replace('i', "İ").to_uppercase(),
            (_, false) => s.to_uppercase(),
        }));
    }
    if name == "timeZoneUpdated" {
        civil::refresh();
        return Ok(Value::Undefined);
    }
    // Qt's says what is in it.
    if name == "contents" {
        let bytes = match &this {
            Value::Js(js) => e.js().bytes(js),
            _ => None,
        };
        let bytes = bytes.ok_or_else(|| Error::new("TypeError: Type error"))?;
        return Ok(Value::str(String::from_utf8_lossy(&bytes)));
    }
    if name == "arg" {
        let mut out = String::new();
        let s = this.to_string();
        let Some(first) = a.first() else {
            return Err(Error::new("String.arg(): Invalid arguments"));
        };
        if a.len() > 1 {
            let text =
                |v: &Value| if let Value::Bool(b) = v { i32::from(*b).to_string() } else { e.js().text(v).to_string() };
            let (out, left) = strings::arg_all(&s, &a.iter().map(text).collect::<Vec<_>>());
            if left > 0 {
                e.warn(&Error::new(format!("QString::arg: {left} argument(s) missing in {s}")));
            }
            return Ok(Value::from(out));
        }
        if strings::placeholders(&s).next().is_none() {
            let shown = match first {
                // Qt has only one text for all whole numbers there.
                Value::Number(n) if *n > f64::from(i32::MIN) && f64::from(*n as i32) == *n => {
                    (*n as i64 as u64).to_string()
                }
                Value::Number(n) => strings::six_digits(*n),
                Value::Bool(b) => i32::from(*b).to_string(),
                v => crate::signature::quoted(&e.js().text(v)),
            };
            let text = format!("QString::arg: Argument missing: {}, {shown}", crate::signature::quoted(&s));
            e.warn(&Error::new(text));
            return Ok(Value::str(s));
        }
        match first {
            Value::Number(n) if n.fract() != 0. || n.abs() > i32::MAX as f64 => {
                strings::arg_real(&mut out, &s, *n, |v| grouped(e, v))
            }
            Value::Number(n) => {
                let v = (n + 0.).to_string();
                strings::arg(&mut out, &s, &v, Some(&grouped(e, &v)))
            }
            Value::Bool(b) => strings::arg(&mut out, &s, if *b { "1" } else { "0" }, None),
            v => strings::arg(&mut out, &s, &e.js().text(v), None),
        }
        return Ok(Value::str(out));
    }
    let category = match name {
        "parseNumber" | "number" => "LC_NUMERIC",
        "toLocaleCurrencyString" => "LC_MONETARY",
        "localeCompare" => "LC_COLLATE",
        _ => "LC_TIME",
    };
    let (l, options, a) = match a.first() {
        // It has no locale to give, only the other text.
        Some(Value::Js(r)) if name != "localeCompare" => {
            (resolve(e, Some(r), category), e.js().get(r, "numberOptions").number() as i32, &a[1..])
        }
        _ => (resolve(e, None, category), 0, a),
    };
    let kind = if name.contains("DateString") {
        0
    } else if name.contains("TimeString") {
        1
    } else {
        2
    };
    let text = || a.first().unwrap_or(&Value::Undefined).to_string();
    match name {
        "localeCompare" => {
            let (s, t) = (this.to_string(), e.js().text(a.first().unwrap_or(&Value::Undefined)).to_string());
            let order = if l.name() == "C" {
                let (mut a, mut b) = (s.encode_utf16(), t.encode_utf16());
                loop {
                    let (x, y) = (a.next(), b.next());
                    match (x, y) {
                        (Some(x), Some(y)) if x == y => {}
                        (Some(x), Some(y)) => break i32::from(x) - i32::from(y),
                        // One begins the other: only the order is told.
                        _ => break i32::from(x.is_some()) - i32::from(y.is_some()),
                    }
                }
            } else {
                let locale = unicode(&l).ok_or_else(|| Error::new("Invalid locale"))?;
                let collator = icu_collator::Collator::try_new(locale.into(), Default::default())
                    .map_err(|_| Error::new("Invalid locale"))?;
                collator.compare(&s, &t) as i32
            };
            Ok(order.into())
        }
        "parseNumber" if text().is_empty() => Ok(Value::Number(f64::NAN)),
        "parseNumber" => parse_number(&l, &text(), options)
            .map(Value::Number)
            .ok_or_else(|| Error::new("Locale: Number.fromLocaleString(): Invalid format")),
        "number" => Ok(Value::str(number(
            &l,
            this.number(),
            a.first().and_then(Value::as_str).map_or("f", |s| s),
            num(a, 1, 2),
            options,
        ))),
        "toLocaleCurrencyString" => Ok(Value::str(currency(&l, this.number(), a.first()))),
        n if n.starts_with("from") => Ok(Value::Date(civil::parse(&l, kind, &text(), a.get(1)).unwrap_or(f64::NAN))),
        _ => {
            let ms = if let Value::Js(r) = this
                && let Some(Value::Date(ms)) = e.js().unpack(&r, Ty::Date)
            {
                ms
            } else {
                f64::NAN
            };
            if matches!(name, "toString" | "toDateString" | "toTimeString") {
                if !ms.is_finite() {
                    return Ok(Value::str("Invalid Date"));
                }
                let pattern = ["ddd MMM d yyyy", "HH:mm:ss", "ddd MMM d HH:mm:ss yyyy 'GMT'"][kind as usize];
                let mut out = civil::format(&Locale::new("C"), kind, ms, Format::Pattern(pattern));
                if kind == 2 {
                    let offset = psychoscript::ClockProvider::utc_offset_ms(&civil::Clock, ms).0;
                    if offset != 0. {
                        out.push_str(&civil::format(&Locale::new("C"), 2, ms, Format::Pattern("tt")))
                    }
                }
                return Ok(Value::str(out));
            }
            Ok(format(&l, kind, ms, a.first()))
        }
    }
}

const LOCAL_DATES: [&str; 3] = ["toLocaleDateString", "toLocaleTimeString", "toLocaleString"];

#[derive(Default)]
struct DateMethods {
    object: Option<u64>,
    define: Option<u64>,
    methods: [Option<u64>; 3],
}

/// A default Qt.locale() consumed immediately by one of our own date
/// formatters cannot escape. Check that constructing it cannot call out.
/// The time extraction itself can still run user code, so commit first.
pub(crate) fn format_system(e: &Engine, date: &crate::js::JsRef, name: &str, style: Option<&Value>) -> Option<Value> {
    let kind = LOCAL_DATES.iter().position(|n| *n == name)?;
    let ids = e.provided::<DateMethods>()?;
    e.js().with(|ctx| {
        let v = date.get(ctx)?;
        if !ctx.has_date_method(v, name, ids.methods[kind]?) || !ctx.pristine_record_writes(ids.object?, ids.define?) {
            return None;
        }
        let locale = resolve(e, None, "LC_TIME");
        let ms = ctx.date_ms(v).unwrap_or(f64::NAN);
        Some(format(&locale, kind as u8, ms, style))
    })
}

pub fn register(e: &Engine) {
    e.register("QtQml", &[], &[("Locale", &LOCALE)]);
    e.js().with(|ctx| {
        let mut ids = DateMethods::default();
        let object = ctx.get_global("Object").expect("standard constructor");
        ids.object = ctx.object_id(object);
        let define = ctx.get(object, "defineProperty").expect("standard method");
        ids.define = ctx.object_id(define);
        for (class, proto, methods) in [
            (
                "Date",
                true,
                &[
                    "toString",
                    "toDateString",
                    "toTimeString",
                    "toLocaleString",
                    "toLocaleDateString",
                    "toLocaleTimeString",
                ][..],
            ),
            ("Date", false, &["fromLocaleString", "fromLocaleTimeString", "fromLocaleDateString", "timeZoneUpdated"]),
            ("Number", true, &["toLocaleString", "toLocaleCurrencyString"]),
            ("Number", false, &["fromLocaleString"]),
            ("String", true, &["localeCompare", "arg", "toLocaleLowerCase", "toLocaleUpperCase"]),
            ("ArrayBuffer", true, &["toString"]),
        ] {
            let ty = ctx.get_global(class).expect("standard constructor");
            let obj = if proto { ctx.get(ty, "prototype").expect("prototype") } else { ty };
            for &name in methods {
                let weak = e.downgrade();
                let op = match (class, name) {
                    ("Number", "fromLocaleString") => "parseNumber",
                    ("Number", "toLocaleString") => "number",
                    ("ArrayBuffer", _) => "contents",
                    _ => name,
                };
                let f = ctx
                    .local_fn(name, move |ctx, args| {
                        let Some(e) = weak.upgrade() else { return Ok(Val::undefined()) };
                        let js = e.js();
                        let this = js.from_js(ctx, args.this());
                        let a: Vec<_> = (0..args.len()).map(|i| js.from_js(ctx, args.get(i))).collect();
                        let v = ctx.with_reentry(|| invoke(&e, op, this, &a)).map_err(|err| js.throw(ctx, &err))?;
                        Ok(js.to_js(ctx, &v))
                    })
                    .expect("prototype method");
                ctx.set(obj, name, f).expect("writable prototype");
                if class == "Date"
                    && let Some(at) = LOCAL_DATES.iter().position(|n| *n == name)
                {
                    ids.methods[at] = ctx.object_id(f);
                }
            }
        }
        e.provide(Rc::new(ids));
    });
}
