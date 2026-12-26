//! How a url reads as text, as `QUrl::toString` has it: decoded where that can't change what it means.
use std::borrow::Cow;
use std::fmt::Write;

/// A path as QML reads it: with forward slashes on Windows too.
pub fn path_text(path: &std::path::Path) -> Cow<'_, str> {
    let text = path.to_string_lossy();
    if cfg!(windows) && text.contains('\\') { text.replace('\\', "/").into() } else { text }
}

/// What stands for itself between other parts of a url, but not on its own.
const NEVER_BARE: &[u8] = b"\"<>\\^`{|}";

pub fn shown(url: &str) -> Cow<'_, str> {
    if !is_valid(url) {
        return Cow::Borrowed("");
    }
    let url = spelled(url);
    let is_bare = |b: u8| !b.is_ascii_control() && !NEVER_BARE.contains(&b);
    if url.bytes().all(|b| b != b'%' && is_bare(b)) {
        return url;
    }
    let bytes = url.as_bytes();
    // With one that stands for nothing, every percent sign is only a sign.
    let stray = (0..bytes.len()).any(|i| bytes[i] == b'%' && escaped(&bytes[i..]).is_none());
    let mut out = String::with_capacity(url.len());
    let mut rest = &*url;
    while let Some(first) = rest.chars().next() {
        if first != '%' {
            if first.is_ascii() && !is_bare(first as u8) {
                escape(&mut out, first as u8)
            } else {
                out.push(first)
            }
            rest = &rest[first.len_utf8()..];
            continue;
        }
        if stray {
            out.push_str("%25");
            rest = &rest[1..];
            continue;
        }
        let run = decoded(rest);
        rest = &rest[run.len() * 3..];
        unescape(&mut out, &run);
    }
    Cow::Owned(out)
}

/// The length of the scheme that a url begins with.
pub(crate) fn scheme(url: &str) -> Option<usize> {
    let end = url.find(|c: char| !c.is_ascii_alphanumeric() && !"+-.".contains(c))?;
    (url.as_bytes()[end] == b':' && url.starts_with(|c: char| c.is_ascii_alphabetic())).then_some(end)
}

/// A colon before the first slash ends a scheme, and a host has no spaces.
fn is_valid(url: &str) -> bool {
    match scheme(url) {
        Some(end) => {
            let host = url[end + 1..].strip_prefix("//").map(|rest| rest.split(['/', '?', '#']).next().unwrap_or(""));
            host.is_none_or(|h| !h.contains(' '))
        }
        None => !url.split(['/', '?', '#']).next().unwrap_or("").contains(':'),
    }
}

/// The scheme and the host in small letters, and a local path with the empty host it has.
fn spelled(url: &str) -> Cow<'_, str> {
    let url = with_small_host(url);
    match schemed(&url) {
        Cow::Owned(text) => Cow::Owned(text),
        Cow::Borrowed(_) => url,
    }
}

fn with_small_host(url: &str) -> Cow<'_, str> {
    let start = scheme(url).map_or(0, |end| end + 1);
    let Some(rest) = url[start..].strip_prefix("//") else { return Cow::Borrowed(url) };
    let all = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = all.rsplit('@').next().unwrap_or("");
    if !host.chars().any(char::is_uppercase) {
        return Cow::Borrowed(url);
    }
    let at = start + 2 + all.len() - host.len();
    Cow::Owned(format!("{}{}{}", &url[..at], host.to_lowercase(), &url[at + host.len()..]))
}

fn schemed(url: &str) -> Cow<'_, str> {
    let Some(end) = scheme(url) else { return Cow::Borrowed(url) };
    let (scheme, rest) = (&url[..end], &url[end + 1..]);
    let scheme = if scheme.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Owned(scheme.to_ascii_lowercase())
    } else {
        Cow::Borrowed(scheme)
    };
    let hostless = scheme == "file" && rest.starts_with('/') && !rest.starts_with("//");
    if !hostless && matches!(scheme, Cow::Borrowed(_)) {
        return Cow::Borrowed(url);
    }
    Cow::Owned(format!("{scheme}:{}{rest}", if hostless { "//" } else { "" }))
}

fn escaped(at: &[u8]) -> Option<u8> {
    let digit = |i: usize| char::from(*at.get(i)?).to_digit(16);
    Some((digit(1)? * 16 + digit(2)?) as u8)
}

/// The bytes of the escapes `text` begins with.
fn decoded(text: &str) -> Vec<u8> {
    text.as_bytes().chunks(3).map_while(|c| if c[0] == b'%' { escaped(c) } else { None }).collect()
}

fn escape(out: &mut String, byte: u8) {
    let _ = write!(out, "%{byte:02X}");
}

fn unescape(out: &mut String, run: &[u8]) {
    for part in run.utf8_chunks() {
        for c in part.valid().chars() {
            let plain =
                if c.is_ascii() { c.is_ascii_alphanumeric() || " -._~".contains(c) } else { !is_noncharacter(c) };
            if plain {
                out.push(c);
                continue;
            }
            c.encode_utf8(&mut [0; 4]).bytes().for_each(|b| escape(out, b));
        }
        part.invalid().iter().for_each(|b| escape(out, *b));
    }
}

fn is_noncharacter(c: char) -> bool {
    let c = u32::from(c);
    (0xfdd0..=0xfdef).contains(&c) || c & 0xfffe == 0xfffe
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_have_forward_slashes() {
        let on_windows = if cfg!(windows) { "C:/a/b" } else { r"C:\a\b" };
        assert_eq!(path_text(std::path::Path::new(r"C:\a\b")), on_windows);
    }
    // Every right side is what Qt 6.8 gave.
    #[test]
    fn reads_as_in_qt() {
        for (url, text) in [
            ("file:///a%20%20b ", "file:///a  b "),
            ("file:///%2f %2F", "file:///%2F %2F"),
            ("file:///%c3%a4", "file:///\u{e4}"),
            ("file:///%C3", "file:///%C3"),
            ("file:///%ff%fe", "file:///%FF%FE"),
            ("file:///%ef%bf%bf", "file:///%EF%BF%BF"),
            ("file:///%ed%a0%80", "file:///%ED%A0%80"),
            ("file:///%f0%9f%98%80", "file:///\u{1f600}"),
            ("file:///%zz", "file:///%25zz"),
            ("file:///%", "file:///%25"),
            ("file:///%2", "file:///%252"),
            ("http://h/a%20b%", "http://h/a%2520b%25"),
            ("file:///%25%32%30", "file:///%2520"),
            ("file:///x{y}|z", "file:///x%7By%7D%7Cz"),
            ("file:///tmp/a#b%23c", "file:///tmp/a#b%23c"),
            ("image://icon/folder?x=%26", "image://icon/folder?x=%26"),
            ("file:/tmp/x", "file:///tmp/x"),
            ("file:tmp", "file:tmp"),
            ("C:/x%20y", "c:/x y"),
            ("../a%20b", "../a b"),
            ("/tmp/a:b", "/tmp/a:b"),
            ("HTTP://User@EXAMPLE.org:80/X?Y#Z", "http://User@example.org:80/X?Y#Z"),
            ("//Host/X", "//host/X"),
            ("image://Theme/Icon", "image://theme/Icon"),
            ("mailto:Me@EXAMPLE.org", "mailto:Me@EXAMPLE.org"),
            ("1:2", ""),
            ("a b:c", ""),
            ("http://a b/", ""),
            ("a\n\tb", "a%0A%09b"),
            ("", ""),
        ] {
            assert_eq!(shown(url), text, "{url}");
        }
        assert!(matches!(shown("file:///tmp/\u{e4} b.png"), Cow::Borrowed(_)));
    }
}
