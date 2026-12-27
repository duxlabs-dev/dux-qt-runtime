//! The clipboard, by the names of formats that Qt gives them on Windows.

use dux_scene::Clipboard;

use super::ffi::{self, OpenedClipboard};

const UNICODE_TEXT: u32 = 13;
const FILES: u32 = 15;
const URIS: &str = "text/uri-list";
const HTML: &str = "HTML Format";
/// A link that is no file, alone.
const URL: &str = "UniformResourceLocatorW";

/// The system's.
pub(crate) struct Shared;

fn format_of(mime: &str) -> u32 {
    match mime {
        "text/plain" => UNICODE_TEXT,
        "text/uri-list" => FILES,
        "text/html" => ffi::format_number(HTML),
        "image/png" => ffi::format_number("PNG"),
        other => ffi::format_number(&format!("application/x-qt-windows-mime;value=\"{other}\"")),
    }
}

/// What a program offers, in the formats of Windows.
pub(crate) fn items(data: Vec<(String, Vec<u8>)>) -> Vec<(u32, Vec<u8>)> {
    let mut all = Vec::new();
    for (mime, bytes) in data {
        if mime == URIS {
            let text = String::from_utf8_lossy(&bytes);
            let mut links = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
            if let Some(link) = links.clone().find(|l| path_of(l).is_none()) {
                all.push((
                    ffi::format_number(URL),
                    link.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect(),
                ));
            }
            if !links.any(|l| path_of(l).is_some()) {
                continue;
            }
        }
        all.push((format_of(&mime), encoded(&mime, bytes)));
    }
    all
}

pub(crate) fn mimes(formats: Vec<u32>) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for mime in formats.into_iter().filter_map(mime_of) {
        if !all.contains(&mime) {
            all.push(mime);
        }
    }
    all
}

pub(crate) fn knows(format: u32) -> bool {
    mime_of(format).is_some()
}

/// The other way. Files count more than a link, which some browsers add to them.
pub(crate) fn data(items: Vec<(u32, Vec<u8>)>) -> Vec<(String, Vec<u8>)> {
    let link = ffi::format_number(URL);
    let files = items.iter().any(|i| i.0 == FILES);
    let items = items.into_iter().filter(|i| !(files && i.0 == link));
    items.filter_map(|(f, bytes)| mime_of(f).map(|m| (m, decoded_as(f, bytes)))).collect()
}

fn decoded_as(format: u32, bytes: Vec<u8>) -> Vec<u8> {
    match mime_of(format) {
        Some(m) if m == URIS && format != FILES => (text_of(&bytes) + "\r\n").into_bytes(),
        Some(m) => decoded(&m, bytes),
        None => bytes,
    }
}

fn mime_of(format: u32) -> Option<String> {
    match format {
        UNICODE_TEXT => return Some("text/plain".into()),
        FILES => return Some("text/uri-list".into()),
        _ => {}
    }
    let name = ffi::format_name(format)?;
    match name.as_str() {
        HTML => Some("text/html".into()),
        "PNG" => Some("image/png".into()),
        URL => Some(URIS.into()),
        name => Some(name.strip_prefix("application/x-qt-windows-mime;value=\"")?.strip_suffix('"')?.into()),
    }
}

fn decoded(mime: &str, bytes: Vec<u8>) -> Vec<u8> {
    match mime {
        "text/plain" => text_of(&bytes).replace("\r\n", "\n").into_bytes(),
        "text/html" => html_of(&bytes),
        "text/uri-list" => urls_of(&bytes).into_bytes(),
        _ => bytes,
    }
}

fn encoded(mime: &str, bytes: Vec<u8>) -> Vec<u8> {
    match mime {
        "text/plain" => {
            let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n").replace('\n', "\r\n");
            text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
        }
        "text/html" => html_for(&bytes),
        "text/uri-list" => files_for(&String::from_utf8_lossy(&bytes)),
        _ => bytes,
    }
}

fn units(bytes: &[u8]) -> impl Iterator<Item = u16> {
    bytes.as_chunks().0.iter().map(|b| u16::from_le_bytes(*b))
}

fn text_of(bytes: &[u8]) -> String {
    char::decode_utf16(units(bytes).take_while(|u| *u != 0)).map(|c| c.unwrap_or('\u{fffd}')).collect()
}

/// The whole document where there is one, or else the part that was copied.
fn html_of(bytes: &[u8]) -> Vec<u8> {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(512)]);
    let number = |key: &str| head.lines().find_map(|l| l.strip_prefix(key)?.trim().parse::<usize>().ok());
    let part = |from, to| bytes.get(number(from)?..number(to)?);
    part("StartHTML:", "EndHTML:").or_else(|| part("StartFragment:", "EndFragment:")).unwrap_or_default().to_vec()
}

fn html_for(html: &[u8]) -> Vec<u8> {
    const BEGIN: &str = "<!--StartFragment-->";
    const END: &str = "<!--EndFragment-->";
    let html = String::from_utf8_lossy(html);
    let marked = if html.contains(BEGIN) { html.into_owned() } else { format!("{BEGIN}{html}{END}") };
    let head = |a: usize, b: usize, c: usize, d: usize| {
        format!(
            "Version:1.0\r\nStartHTML:{a:010}\r\nEndHTML:{b:010}\r\nStartFragment:{c:010}\r\nEndFragment:{d:010}\r\n"
        )
    };
    let start = head(0, 0, 0, 0).len();
    let from = marked.find(BEGIN).map_or(0, |i| i + BEGIN.len());
    let to = marked.find(END).unwrap_or(marked.len());
    let mut all = head(start, start + marked.len(), start + from, start + to).into_bytes();
    all.extend(marked.as_bytes());
    all.push(0);
    all
}

/// Of a `DROPFILES`: where the names begin, a point, two flags of which the last says that they are in UTF-16. Each ends
/// in a zero, the last in two.
fn urls_of(bytes: &[u8]) -> String {
    let word = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let (Some(from), Some(1..)) = (word(0), word(16)) else { return String::new() };
    let names: Vec<u16> = bytes.get(from as usize..).map(|b| units(b).collect()).unwrap_or_default();
    let names = names.split(|u| *u == 0).take_while(|n| !n.is_empty()).map(String::from_utf16_lossy);
    names.map(|n| file_url(&n) + "\r\n").collect()
}

fn files_for(urls: &str) -> Vec<u8> {
    let mut all = vec![0; 20];
    (all[0], all[16]) = (20, 1);
    for path in urls.lines().filter_map(|l| path_of(l.trim())) {
        all.extend(path.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
    }
    all.extend([0; 2]);
    all
}

fn path_of(url: &str) -> Option<String> {
    let rest = url.strip_prefix("file:")?;
    let path = rest.strip_prefix("///").unwrap_or(rest).as_bytes();
    let digit = |i: usize| path.get(i).and_then(|b| char::from(*b).to_digit(16));
    let (mut bytes, mut i) = (Vec::new(), 0);
    while i < path.len() {
        match (path[i], digit(i + 1), digit(i + 2)) {
            (b'%', Some(high), Some(low)) => {
                bytes.push((high * 16 + low) as u8);
                i += 3;
            }
            (b, ..) => {
                bytes.push(b);
                i += 1;
            }
        }
    }
    Some(String::from_utf8_lossy(&bytes).replace('/', "\\"))
}

fn file_url(path: &str) -> String {
    let path = path.replace('\\', "/");
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"/:-._~!$&'()*+,;=@".contains(&b);
    let escaped: String =
        path.bytes().map(|b| if plain(b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect();
    // A server's name stands where a disk has none.
    if escaped.starts_with("//") { format!("file:{escaped}") } else { format!("file:///{escaped}") }
}

impl Clipboard for Shared {
    fn formats(&self) -> Vec<String> {
        mimes(OpenedClipboard::new().map(|c| c.formats()).unwrap_or_default())
    }

    fn data(&self, mime: &str) -> Option<Vec<u8>> {
        let clipboard = OpenedClipboard::new()?;
        let of = |format| clipboard.get(format).map(|d| decoded_as(format, d));
        of(format_of(mime)).or_else(|| (mime == URIS).then(|| of(ffi::format_number(URL)))?)
    }

    fn set(&self, items: Vec<(String, Vec<u8>)>) {
        if let Some(c) = OpenedClipboard::new() {
            c.set(&self::items(items));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_and_html_come_back_as_they_were() {
        for (mime, data) in [("text/plain", "a\nü 😀"), ("text/html", "<b>ü</b>")] {
            let back = decoded(mime, encoded(mime, data.into()));
            assert!(String::from_utf8(back).unwrap().contains(data), "{mime}");
        }
        assert_eq!(text_of(&encoded("text/plain", b"a\nb".to_vec())), "a\r\nb");
        let html = html_for(b"<i>x</i>");
        let text = String::from_utf8_lossy(&html);
        let at = |key: &str| text.lines().find_map(|l| l.strip_prefix(key)).unwrap().parse::<usize>().unwrap();
        assert_eq!(&text[at("StartFragment:")..at("EndFragment:")], "<i>x</i>");
    }

    #[test]
    fn files_become_links() {
        let mut drop = vec![0u8; 20];
        (drop[0], drop[16]) = (20, 1);
        drop.extend("C:\\a b\\ü.txt\0\\\\nas\\x\0\0".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(urls_of(&drop), "file:///C:/a%20b/%C3%BC.txt\r\nfile://nas/x\r\n");
        assert_eq!(urls_of(b"short"), "");
        let urls = "file:///C:/a%20b/%C3%BC.txt\r\nfile://nas/x\r\n";
        assert_eq!(urls_of(&files_for(urls)), urls);
    }

    #[test]
    fn links_that_are_no_files() {
        let list = |text: &str| items(vec![(URIS.into(), text.into())]);
        let back =
            |text: &str| data(list(text)).into_iter().map(|d| String::from_utf8(d.1).unwrap()).collect::<Vec<_>>();
        assert_eq!(back("https://example.org/a?b=\u{fc}\r\n"), ["https://example.org/a?b=\u{fc}\r\n"]);
        assert_eq!(back("# made by hand\r\nfile:///C:/a%20b\r\nhttps://example.org\r\n"), ["file:///C:/a%20b\r\n"]);
        assert_eq!(mimes(list("file:///C:/a\r\nhttps://example.org").iter().map(|i| i.0).collect()), [URIS]);
        assert!(back("").is_empty());
    }

    #[test]
    fn the_systems_clipboard_keeps_what_it_is_given() {
        let before = ffi::clipboard_count();
        Shared.set(vec![("text/plain".into(), b"one\ntwo".to_vec()), ("application/x-dux".into(), vec![1, 2, 3])]);
        assert_ne!(ffi::clipboard_count(), before);
        assert_eq!(Shared.text(), "one\ntwo");
        let formats = Shared.formats();
        assert!(["text/plain", "application/x-dux"].iter().all(|f| formats.iter().any(|g| g == f)), "{formats:?}");
        // Windows may round the size of memory up.
        assert!(Shared.data("application/x-dux").unwrap().starts_with(&[1, 2, 3]));
    }
}
