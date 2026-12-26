//! Paths as strings with forward slashes, as QDir handles them on every platform.

use std::path::{Path, PathBuf};

/// Decode only pairs of hexadecimal digits. A path can contain a literal
/// percent sign and, on Unix, bytes that are not UTF-8.
pub fn unescape(mut path: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(path.len());
    while let Some((&first, rest)) = path.split_first() {
        if first == b'%'
            && let [a, b, tail @ ..] = rest
            && let Some(hi) = char::from(*a).to_digit(16)
            && let Some(lo) = char::from(*b).to_digit(16)
        {
            bytes.push((hi * 16 + lo) as u8);
            path = tail;
        } else {
            bytes.push(first);
            path = rest;
        }
    }
    bytes
}

pub fn to_string(path: &Path) -> String {
    let text = path.to_string_lossy().into_owned();
    if cfg!(windows) { text.replace('\\', "/") } else { text }
}

/// `QDir::cleanPath()`: without `.`, `..` and repeated separators, resolved by text alone.
pub fn clean(path: &str) -> String {
    let path = if cfg!(windows) { path.replace('\\', "/") } else { path.to_owned() };
    let (root, rest) = split_root(&path);
    let mut parts: Vec<&str> = Vec::new();
    for part in rest.split('/') {
        match part {
            "" | "." => {}
            ".." if parts.last().is_some_and(|p| *p != "..") => _ = parts.pop(),
            ".." if !root.is_empty() => {}
            part => parts.push(part),
        }
    }
    let joined = parts.join("/");
    match (root.is_empty(), joined.is_empty()) {
        (true, true) if !path.is_empty() => ".".into(),
        _ => format!("{root}{joined}"),
    }
}

/// `QFileInfo::absoluteFilePath()`.
pub fn absolute(path: &str, cwd: &Path) -> String {
    if is_absolute(path) { clean(path) } else { clean(&format!("{}/{path}", to_string(cwd))) }
}

/// `QDir::isAbsolutePath()`.
pub fn is_absolute(path: &str) -> bool {
    !split_root(path).0.is_empty()
}

fn split_root(path: &str) -> (&str, &str) {
    let bytes = path.as_bytes();
    let drive = cfg!(windows) && bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    let root = match bytes {
        [_, _, b'/' | b'\\', ..] if drive => 3,
        [b'/', b'/', ..] if cfg!(windows) => 2,
        [b'/', ..] => 1,
        _ => 0,
    };
    path.split_at(root)
}

/// The entries of a directory in QDir's default order: by name, ignoring case.
pub fn sorted_entries(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    paths.sort_by_cached_key(|p| {
        let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        (name.to_lowercase(), name)
    });
    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_like_qdir() {
        let cases = [
            ("/a/./b/../c//d/", "/a/c/d"),
            ("/../a", "/a"),
            ("a/../..", ".."),
            ("a/..", "."),
            ("./x", "x"),
            ("/", "/"),
            ("", ""),
        ];
        for (path, expected) in cases {
            assert_eq!(clean(path), expected, "{path}");
        }
        assert_eq!(absolute("../x.qml", Path::new("/home/me")), "/home/x.qml");
    }
}
