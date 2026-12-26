//! The part of an `image://icon/` URL that says which icon.
//!
//! Ported from src/core/iconimageprovider.cpp of dux-qt-runtime (LGPL-3.0-only).

/// The start of the URL of every icon.
pub const URL_PREFIX: &str = "image://icon/";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IconRequest {
    /// The name of a theme icon, or the absolute path of a file.
    pub icon: String,
    /// The directory a file named like the icon may be in. An empty one is the root.
    pub path: Option<String>,
    /// The icon drawn if there is no such one.
    pub fallback: String,
    /// `rrggbb` for the text colour of symbolic icons.
    pub color: Option<String>,
}

/// Splits the text at the last `?key=` or `&key=`, if what follows is a valid value.
fn take_last<'a>(text: &mut &'a str, key: &str, valid: impl Fn(&str) -> bool) -> Option<&'a str> {
    let whole = *text;
    let at = ['?', '&'].iter().filter_map(|c| whole.rfind(&format!("{c}{key}="))).max()?;
    let value = &whole[at + key.len() + 2..];
    valid(value).then(|| {
        *text = &whole[..at];
        value
    })
}

impl IconRequest {
    /// Reads what follows [`URL_PREFIX`].
    ///
    /// `rev` only makes the URL another one. It is read as the last parameter only, and `color` as the last one before
    /// it. A name or path that ends like a valid one of them is the one exception.
    pub fn parse(id: &str) -> Self {
        let mut rest = id;
        take_last(&mut rest, "rev", |v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()));
        let color = take_last(&mut rest, "color", |v| v.len() == 6 && v.bytes().all(|b| b.is_ascii_hexdigit()));
        let request = Self { color: color.map(str::to_owned), ..Self::default() };
        if let Some((icon, path)) = rest.split_once("?path=") {
            Self { icon: icon.into(), path: Some(path.into()), ..request }
        } else if let Some((icon, fallback)) = rest.split_once("?fallback=") {
            Self { icon: icon.into(), fallback: fallback.into(), ..request }
        } else {
            Self { icon: rest.into(), ..request }
        }
    }
}

/// The URL of an icon. Empty parts are left out.
pub fn icon_url(icon: &str, path: &str, fallback: &str) -> String {
    let mut url = format!("{URL_PREFIX}{icon}");
    for (key, value) in [("path", path), ("fallback", fallback)] {
        if !value.is_empty() {
            url += &format!("?{key}={value}");
        }
    }
    url
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_requests() {
        // id, icon, path, fallback, color
        let cases = [
            ("folder", "folder", "", "", ""),
            ("folder?fallback=inode-directory", "folder", "", "inode-directory", ""),
            ("tray?path=/opt/app/icons", "tray", "/opt/app/icons", "", ""),
            ("tray?path=/opt/a&b/icons", "tray", "/opt/a&b/icons", "", ""),
            ("tray?path=/tmp/a&b=c", "tray", "/tmp/a&b=c", "", ""),
            ("x?fallback=/tmp/a&b=c%2B+.png", "x", "", "/tmp/a&b=c%2B+.png", ""),
            ("tray?path=/opt/app?fallback=folder", "tray", "/opt/app?fallback=folder", "", ""),
            ("folder?rev=3", "folder", "", "", ""),
            ("folder?fallback=inode-directory&rev=12", "folder", "", "inode-directory", ""),
            ("tray?path=/opt/a&b/icons&rev=3", "tray", "/opt/a&b/icons", "", ""),
            ("folder?rev=3&fallback=x", "folder?rev=3&fallback=x", "", "", ""),
            ("folder?rev=3#frag", "folder?rev=3#frag", "", "", ""),
            ("folder?rev=", "folder?rev=", "", "", ""),
            ("folder?size=48", "folder?size=48", "", "", ""),
            ("/tmp/what?.png", "/tmp/what?.png", "", "", ""),
            ("/tmp/a?b=c.png", "/tmp/a?b=c.png", "", "", ""),
            ("/tmp/a?b.png?rev=3", "/tmp/a?b.png", "", "", ""),
            ("/tmp/a?b.png?fallback=missing&rev=3", "/tmp/a?b.png", "", "missing", ""),
            ("folder?color=e6E9ef", "folder", "", "", "e6E9ef"),
            ("folder?color=e6e9ef&rev=3", "folder", "", "", "e6e9ef"),
            ("tray?path=/opt/a&b/icons&color=e6e9ef&rev=3", "tray", "/opt/a&b/icons", "", "e6e9ef"),
            ("x?fallback=folder&color=e6e9ef", "x", "", "folder", "e6e9ef"),
            ("folder?rev=3&color=e6e9ef", "folder?rev=3", "", "", "e6e9ef"),
            ("folder?color=", "folder?color=", "", "", ""),
            ("folder?color=fff&rev=3", "folder?color=fff", "", "", ""),
            ("folder?color=ffe6e9ef", "folder?color=ffe6e9ef", "", "", ""),
            ("folder?color=#e6e9ef", "folder?color=#e6e9ef", "", "", ""),
            ("folder?color=e6e9eg", "folder?color=e6e9eg", "", "", ""),
        ];
        for (id, icon, path, fallback, color) in cases {
            let request = IconRequest::parse(id);
            let found = (&*request.icon, request.path.as_deref().unwrap_or(""), &*request.fallback);
            assert_eq!(found, (icon, path, fallback), "{id}");
            assert_eq!(request.color.unwrap_or_default(), color, "{id}");
        }
    }

    #[test]
    fn keeps_an_empty_path() {
        for (id, path) in [("t?path=", Some("")), ("t?path=&rev=3", Some("")), ("t", None), ("t?fallback=f", None)] {
            assert_eq!(IconRequest::parse(id).path.as_deref(), path, "{id}");
        }
    }

    #[test]
    fn builds_urls() {
        assert_eq!(icon_url("folder", "", ""), "image://icon/folder");
        assert_eq!(icon_url("tray", "/opt/app", ""), "image://icon/tray?path=/opt/app");
        assert_eq!(icon_url("a", "", "b"), "image://icon/a?fallback=b");
    }
}
