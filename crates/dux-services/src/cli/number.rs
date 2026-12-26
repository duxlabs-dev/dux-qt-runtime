//! Numbers and switches as CLI11 reads them, which is what `strtoll` does and a few spellings more.

pub fn is_space(c: char) -> bool {
    c.is_ascii_whitespace() || c == '\x0b'
}

/// `strtoll`: the number at the start of a text and how long it is, or nothing if it is too large.
fn strtoll(text: &str, base: u32) -> Option<(i64, usize)> {
    let bytes = text.as_bytes();
    let mut i = bytes.iter().take_while(|b| is_space(char::from(**b))).count();
    let negative = bytes.get(i) == Some(&b'-');
    if matches!(bytes.get(i), Some(b'-' | b'+')) {
        i += 1;
    }
    let mut base = base;
    if base == 0 {
        let hex = bytes.get(i) == Some(&b'0')
            && matches!(bytes.get(i + 1), Some(b'x' | b'X'))
            && bytes.get(i + 2).is_some_and(u8::is_ascii_hexdigit);
        (base, i) = match bytes.get(i) {
            _ if hex => (16, i + 2),
            Some(b'0') => (8, i),
            _ => (10, i),
        };
    }
    let start = i;
    let mut number = 0i128;
    while let Some(digit) = bytes.get(i).and_then(|b| char::from(*b).to_digit(base)) {
        number = (number * i128::from(base) + i128::from(digit)).min(i128::from(u64::MAX));
        i += 1;
    }
    if i == start {
        return Some((0, 0));
    }
    i64::try_from(if negative { -number } else { number }).ok().map(|n| (n, i))
}

/// The number, or as an error the part of it that could be read.
pub fn to_integer(text: &str, bits: u32) -> Result<i64, i64> {
    let fits = |n: i64| n == n << (64 - bits) >> (64 - bits);
    if text.is_empty() {
        return Err(0);
    }
    let (number, length) = strtoll(text, 0).ok_or(0)?;
    if length == text.len() && fits(number) {
        return Ok(number);
    }
    if text == "true" {
        return Ok(1);
    }
    if text.contains(['_', '\'']) {
        return to_integer(&text.replace(['_', '\''], ""), bits);
    }
    let trimmed = text.trim_matches(is_space);
    if trimmed.len() != text.len() {
        return to_integer(trimmed, bits);
    }
    let (sign, digits) = match text.split_at_checked(1) {
        Some((sign @ ("-" | "+"), digits)) => (sign, digits),
        _ => ("", text),
    };
    let base = match digits.get(..2) {
        Some("0o" | "0O") => 8,
        Some("0b" | "0B") => 2,
        _ => return Err(number),
    };
    let digits = &digits[2..];
    if !digits.starts_with(|c: char| c.is_ascii_digit()) {
        return Err(number);
    }
    let digits = format!("{sign}{digits}");
    let (number, length) = strtoll(&digits, base).ok_or(number)?;
    if length == digits.len() && fits(number) { Ok(number) } else { Err(number) }
}

/// What a flag was set to: positive if on. Nothing if it is no such value.
fn to_flag(text: &str) -> Option<i64> {
    match text.to_ascii_lowercase().as_str() {
        "true" | "on" | "yes" | "enable" | "t" | "y" | "+" => Some(1),
        "false" | "off" | "no" | "disable" | "f" | "n" | "-" | "0" => Some(-1),
        text => strtoll(text, 0).filter(|(_, length)| *length == text.len()).map(|(number, _)| number),
    }
}

pub fn flag_is_on(text: &str) -> Option<bool> {
    // A number that is too large is still one.
    let too_large = || strtoll(&text.to_ascii_lowercase(), 0).is_none().then(|| !text.starts_with('-'));
    to_flag(text).map(|n| n > 0).or_else(too_large)
}

/// The sum of what a counting flag was set to each time.
pub fn sum(values: &[String]) -> i64 {
    let integers = values.iter().try_fold(0i64, |sum, v| sum.checked_add(to_integer(v, 64).ok()?));
    integers.unwrap_or_else(|| {
        let numbers = values.iter().map(|v| v.trim().parse::<f64>().ok().or_else(|| to_flag(v).map(|n| n as f64)));
        match numbers.sum::<Option<f64>>() {
            Some(sum) => sum as i64,
            None => to_integer(&values.concat(), 64).unwrap_or_else(|prefix| prefix),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integers() {
        for (text, number) in [
            ("12", 12),
            ("-12", -12),
            (" 12 ", 12),
            ("0x1F", 31),
            ("017", 15),
            ("0o17", 15),
            ("-0b101", -5),
            ("1_000'000", 1_000_000),
            ("true", 1),
        ] {
            assert_eq!(to_integer(text, 64), Ok(number), "{text}");
        }
        assert_eq!(to_integer("2147483648", 32), Err(2147483648));
        assert_eq!(to_integer("12a", 64), Err(12));
        for bad in ["", "a", "0b", "0x", "99999999999999999999", "0o8"] {
            assert!(to_integer(bad, 64).is_err(), "{bad}");
        }
    }

    #[test]
    fn flags() {
        assert_eq!(flag_is_on("Yes"), Some(true));
        assert_eq!(flag_is_on("0"), Some(false));
        assert_eq!(flag_is_on("7"), Some(true));
        assert_eq!(flag_is_on("maybe"), None);
        assert_eq!(flag_is_on("-99999999999999999999"), Some(false));
        let sum = |values: &[&str]| super::sum(&values.iter().map(|v| v.to_string()).collect::<Vec<_>>());
        assert_eq!(sum(&["true", "true"]), 2);
        assert_eq!(sum(&["3", "yes"]), 4);
        assert_eq!(sum(&["nope"]), 0);
    }
}
