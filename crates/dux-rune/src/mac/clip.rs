//! The clipboard and what drags carry. Types are MIME names outside and uniform type identifiers on the pasteboard.

use std::sync::atomic::{AtomicU32, Ordering};

use dux_scene::Clipboard;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSBitmapImageRep, NSPasteboard, NSPasteboardItem, NSPasteboardWriting};
use objc2_foundation::{NSArray, NSData, NSString, NSURL};

use super::ffi;

pub(crate) struct MacClipboard(Retained<NSPasteboard>);

/// MIME types with an identifier of the system's own.
const TYPES: [(&str, &str); 6] = [
    ("text/plain", "public.utf8-plain-text"),
    ("text/html", "public.html"),
    (URIS, "public.file-url"),
    ("text/rtf", "public.rtf"),
    (PNG, "public.png"),
    ("application/pdf", "com.adobe.pdf"),
];
const URIS: &str = "text/uri-list";
const PNG: &str = "image/png";
/// A link that isn't a file's.
const URL: &str = "public.url";
/// What most Mac programs copy images as.
const TIFF: &str = "public.tiff";

fn base(mime: &str) -> &str {
    mime.split(';').next().unwrap_or(mime).trim()
}

/// Ahead of types that have no identifier. An identifier has no slash, so `--` stands for it. Qt does the same, which
/// lets programs of both kinds swap data.
const ANY: &str = "com.trolltech.anymime.";
/// Next to those types in a drag. Windows take it by this one, as they can't be registered for all there are. Also Qt's.
const OTHERS: &str = "com.trolltech.qt.MimeTypeName";

/// What windows take without having heard of the types: undeclared ones have to be named to AppKit.
pub(crate) fn taken() -> Vec<&'static str> {
    TYPES.iter().map(|t| t.1).chain([URL, TIFF, OTHERS]).collect()
}

pub(crate) fn to_system(mime: &str) -> String {
    let known = TYPES.iter().find(|t| t.0 == base(mime));
    known.map_or_else(|| format!("{ANY}{}", mime.replace('/', "--")), |t| t.1.into())
}

fn to_mime(system: &str) -> Option<String> {
    match system {
        URL => Some(URIS.into()),
        TIFF => Some(PNG.into()),
        _ => match system.strip_prefix(ANY) {
            Some(mime) => Some(mime.replace("--", "/")),
            None => TYPES.iter().find(|t| t.1 == system).map(|t| t.0.into()),
        },
    }
}

pub(crate) fn formats(board: &NSPasteboard) -> Vec<String> {
    let mut out = Vec::new();
    for t in board.types().iter().flat_map(|t| t.iter()) {
        if let Some(mime) = to_mime(&t.to_string())
            && !out.contains(&mime)
        {
            out.push(mime);
        }
    }
    out
}

pub(crate) fn read(board: &NSPasteboard, mime: &str) -> Option<Vec<u8>> {
    let of = |system: &str| board.dataForType(&NSString::from_str(system));
    let data = match base(mime) {
        URIS => {
            let uris: Vec<_> = board.pasteboardItems()?.iter().filter_map(|i| uri(&i)).collect();
            return (!uris.is_empty()).then(|| uris.join("\r\n").into_bytes());
        }
        PNG => of(&to_system(PNG)).or_else(|| ffi::png(&*NSBitmapImageRep::imageRepWithData(&*of(TIFF)?)?)),
        _ => of(&to_system(mime)),
    };
    data.map(|d| d.to_vec())
}

fn uri(item: &NSPasteboardItem) -> Option<String> {
    let of = |t: &str| item.stringForType(&NSString::from_str(t));
    let text = of(&to_system(URIS)).or_else(|| of(URL))?;
    // The Finder may name a file by its number rather than its path.
    let path = NSURL::URLWithString(&text).filter(|u| u.isFileURL()).and_then(|u| u.filePathURL());
    let uri = path.and_then(|u| u.absoluteString()).unwrap_or(text).to_string();
    // Qt's programs name this machine, which means the same as no name. Those who read the path don't expect one.
    match uri.strip_prefix("file://localhost/") {
        Some(path) => Some(format!("file:///{path}")),
        None => Some(uri),
    }
}

/// What a drag carries, for windows of any program with Qt's rules.
pub(crate) fn dragged(data: &[(String, Vec<u8>)]) -> Vec<Retained<NSPasteboardItem>> {
    let items = items(data);
    if let Some((mime, _)) = data.iter().find(|d| to_system(&d.0).starts_with(ANY)) {
        items[0].setString_forType(&NSString::from_str(mime), &NSString::from_str(OTHERS));
    }
    items
}

/// The first item holds every type. Further URIs get items of their own, as the pasteboard wants them.
pub(crate) fn items(data: &[(String, Vec<u8>)]) -> Vec<Retained<NSPasteboardItem>> {
    let mut out = vec![NSPasteboardItem::new()];
    for (mime, bytes) in data {
        if base(mime) == URIS {
            let text = String::from_utf8_lossy(bytes);
            let uris = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
            for (i, uri) in uris.enumerate() {
                if i == out.len() {
                    out.push(NSPasteboardItem::new());
                }
                let kind = if uri.starts_with("file:") { to_system(URIS) } else { URL.into() };
                out[i].setString_forType(&NSString::from_str(uri), &NSString::from_str(&kind));
            }
        } else {
            out[0].setData_forType(&NSData::with_bytes(bytes), &NSString::from_str(&to_system(mime)));
        }
    }
    out
}

impl MacClipboard {
    pub fn general() -> Self {
        Self(NSPasteboard::generalPasteboard())
    }

    /// A clipboard only this process knows of. The system's own unique names are of the clock, and two threads that ask
    /// at once can get the same.
    pub fn private() -> Self {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let name = format!("dux-rune.{}.{}", std::process::id(), MADE.fetch_add(1, Ordering::Relaxed));
        let board = NSPasteboard::pasteboardWithName(&NSString::from_str(&name));
        // What an earlier process of this number may have left.
        board.clearContents();
        Self(board)
    }

    pub fn change_count(&self) -> isize {
        self.0.changeCount()
    }
}

impl Clipboard for MacClipboard {
    fn text(&self) -> String {
        self.0.stringForType(&NSString::from_str(TYPES[0].1)).map_or_else(String::new, |s| s.to_string())
    }

    fn formats(&self) -> Vec<String> {
        formats(&self.0)
    }

    fn data(&self, mime: &str) -> Option<Vec<u8>> {
        read(&self.0, mime)
    }

    fn set(&self, data: Vec<(String, Vec<u8>)>) {
        self.0.clearContents();
        if !data.is_empty() {
            let items: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> =
                items(&data).into_iter().map(ProtocolObject::from_retained).collect();
            self.0.writeObjects(&NSArray::from_retained_slice(&items));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holds_text_and_other_data() {
        let c = MacClipboard::private();
        c.set_text("héllo");
        assert_eq!((c.text(), c.formats()), ("héllo".into(), vec!["text/plain".into()]));
        assert_eq!(c.data("text/plain;charset=utf-8").unwrap(), "héllo".as_bytes());
        c.set(vec![("application/x-dux".into(), vec![1, 0, 2]), (PNG.into(), vec![9])]);
        assert_eq!(c.data("application/x-dux").unwrap(), [1, 0, 2]);
        assert_eq!(c.data(PNG).unwrap(), [9]);
        assert!(c.text().is_empty() && c.data("text/html").is_none());
        c.set(Vec::new());
        assert!(c.formats().is_empty());
    }

    #[test]
    fn private_ones_are_apart() {
        let start = std::sync::Barrier::new(8);
        let names = std::thread::scope(|s| {
            let name = || {
                start.wait();
                (0..50).map(|_| MacClipboard::private().0.name().to_string()).collect::<Vec<_>>()
            };
            let threads: Vec<_> = (0..8).map(|_| s.spawn(name)).collect();
            threads.into_iter().flat_map(|t| t.join().unwrap()).collect::<std::collections::HashSet<_>>()
        });
        assert_eq!(names.len(), 8 * 50);
    }

    #[test]
    fn marks_types_of_programs() {
        let types = |mime: &str| {
            let types = dragged(&[(mime.into(), vec![1])])[0].types();
            types.iter().map(|t| t.to_string()).collect::<Vec<_>>()
        };
        assert_eq!(types("application/x-dux"), ["com.trolltech.anymime.application--x-dux", OTHERS]);
        assert_eq!(types("text/plain"), ["public.utf8-plain-text"]);
    }

    #[test]
    fn holds_several_uris() {
        let c = MacClipboard::private();
        c.set(vec![(URIS.into(), b"file:///tmp/a%20b\r\n# note\r\nhttps://example.org/\r\n".to_vec())]);
        assert_eq!(c.data(URIS).unwrap(), b"file:///tmp/a%20b\r\nhttps://example.org/");
        assert_eq!(c.formats(), [URIS]);
    }

    #[test]
    fn leaves_this_machine_out_of_file_uris() {
        let c = MacClipboard::private();
        c.set(vec![(URIS.into(), b"file://localhost/tmp/a%20b\r\nfile://elsewhere/c".to_vec())]);
        assert_eq!(c.data(URIS).unwrap(), b"file:///tmp/a%20b\r\nfile://elsewhere/c");
    }

    #[test]
    fn gives_tiff_images_as_png() {
        let c = MacClipboard::private();
        let red = dux_scene::Pixels { width: 1, height: 1, rgba: vec![255, 0, 0, 255].into() };
        c.0.clearContents();
        c.0.setData_forType(Some(&NSData::with_bytes(&super::super::image::tiff(&red))), &NSString::from_str(TIFF));
        assert_eq!(c.formats(), [PNG]);
        assert!(c.data(PNG).unwrap().starts_with(b"\x89PNG"));
    }
}
