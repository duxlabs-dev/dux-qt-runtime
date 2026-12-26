//! Strings and numbers as QDebug, QString and QTextStream print and read them.

use std::fmt::Write;

/// A string as `qDebug() << string` prints it: quoted, with anything unprintable escaped.
pub fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if printable(c) => out.push(c),
            c if (c as u32) < 0x10000 => _ = write!(out, "\\u{:04X}", c as u32),
            c => _ = write!(out, "\\U{:08X}", c as u32),
        }
    }
    out.push('"');
    out
}

fn printable(c: char) -> bool {
    let code = c as u32;
    let format = matches!(code, 0xad | 0x600..=0x605 | 0x61c | 0x200b..=0x200f | 0x2028..=0x202e | 0x2060..=0x206f
        | 0xfeff | 0xfff9..=0xfffb | 0xe0000..=0xe0fff);
    let private = matches!(code, 0xe000..=0xf8ff | 0xf0000..=0x10ffff);
    !c.is_control() && !format && !private && code & 0xfffe != 0xfffe
}

/// `QString::number(double)`: `%g` with six significant digits.
pub fn number(value: f64) -> String {
    const DIGITS: i32 = 6;
    if value.is_nan() {
        return "nan".into();
    }
    if value.is_infinite() {
        return if value > 0.0 { "inf" } else { "-inf" }.into();
    }
    if value == 0.0 {
        return "0".into();
    }
    let scientific = format!("{:.*e}", DIGITS as usize - 1, value);
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let trim = |s: &str| match s.contains('.') {
        true => s.trim_end_matches('0').trim_end_matches('.').to_owned(),
        false => s.to_owned(),
    };
    if !(-4..DIGITS).contains(&exponent) {
        let sign = if exponent < 0 { '-' } else { '+' };
        return format!("{}e{sign}{:02}", trim(mantissa), exponent.abs());
    }
    trim(&format!("{:.*}", (DIGITS - 1 - exponent).max(0) as usize, value))
}

/// `QString::toInt()` in base 10.
pub fn to_int(text: &str) -> Option<i32> {
    text.trim().parse().ok()
}

/// `QString::toDouble()`.
pub fn to_double(text: &str) -> Option<f64> {
    let text = text.trim();
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    match digits.to_ascii_lowercase().as_str() {
        "inf" => return Some(if text.starts_with('-') { f64::NEG_INFINITY } else { f64::INFINITY }),
        "nan" if digits.len() == text.len() => return Some(f64::NAN),
        _ => {}
    }
    // Rust also reads "infinity", which Qt does not.
    if !digits.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-')) {
        return None;
    }
    text.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// A JSON string literal as `QJsonDocument::toJson()` writes it.
pub fn json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => _ = write!(out, "\\u{:04x}", c as u32),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_print_like_qt() {
        let cases = [
            (0.0, "0"),
            (1.0, "1"),
            (0.1, "0.1"),
            (1.0 / 3.0, "0.333333"),
            (123456.0, "123456"),
            (1234567.0, "1.23457e+06"),
            (0.0001, "0.0001"),
            (0.00001, "1e-05"),
            (-2.5, "-2.5"),
            (999999.5, "1e+06"),
        ];
        for (value, expected) in cases {
            assert_eq!(number(value), expected);
        }
    }

    #[test]
    fn numbers_parse_like_qt() {
        assert_eq!(to_int(" 12 "), Some(12));
        assert_eq!(to_int("+5"), Some(5));
        assert_eq!(to_int("0x10"), None);
        assert_eq!(to_int("3000000000"), None);
        assert_eq!(to_double("1e3"), Some(1000.0));
        assert_eq!(to_double("1.5 "), Some(1.5));
        assert_eq!(to_double("infinity"), None);
        assert_eq!(to_double(""), None);
    }

    #[test]
    fn strings_are_quoted_like_qdebug() {
        assert_eq!(quote("a \"b\" \\ \n é"), "\"a \\\"b\\\" \\\\ \\n é\"");
        assert_eq!(quote("\u{1}"), "\"\\u0001\"");
    }
}
