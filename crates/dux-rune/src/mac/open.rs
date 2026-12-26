//! Links and files that the system opens with this app, also those that started it.

use std::rc::Rc;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_foundation::NSAppleEventDescriptor;

use super::ffi::{self, EventKind, Notified, Target};

/// `kAEGetURL` and `kAEOpenDocuments`.
const LINK: EventKind = (*b"GURL", *b"GURL");
const FILES: EventKind = (*b"aevt", *b"odoc");

/// Takes the system's requests until it is dropped.
pub(crate) struct Opened {
    _target: Rc<Retained<Target>>,
    _launch: Notified,
}

impl Opened {
    /// To be made before the app launches: what started it arrives while it does.
    pub fn new(mtm: MainThreadMarker, f: impl Fn(Vec<String>) + 'static) -> Self {
        let target = Rc::new(Target::new(mtm, move |event| {
            let urls = event.and_then(|e| e.downcast_ref()).map(urls).unwrap_or_default();
            if !urls.is_empty() {
                f(urls);
            }
        }));
        let take = |t: &Target| [LINK, FILES].into_iter().for_each(|k| ffi::take_events(t, k));
        take(&target);
        // AppKit has put its own in place by then, and not yet let the first event through.
        let again = Rc::downgrade(&target);
        let launch = Notified::new(mtm, ffi::will_launch(), move || again.upgrade().iter().for_each(|t| take(t)));
        Self { _target: target, _launch: launch }
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        [LINK, FILES].into_iter().for_each(ffi::ignore_events);
    }
}

fn urls(event: &NSAppleEventDescriptor) -> Vec<String> {
    let Some(what) = ffi::direct_object(event) else { return Vec::new() };
    if ffi::event_id(event) == LINK.1 {
        return what.stringValue().map(|s| s.to_string()).into_iter().collect();
    }
    let file = |d: &NSAppleEventDescriptor| {
        let url = d.fileURLValue()?;
        // The Finder may name a file by its number rather than its path.
        Some(url.filePathURL().unwrap_or(url).absoluteString()?.to_string())
    };
    match what.numberOfItems() {
        0 => file(&what).into_iter().collect(),
        n => (1..=n).filter_map(|i| file(&*what.descriptorAtIndex(i)?)).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_foundation::{NSString, NSURL};

    #[test]
    fn links_and_files() {
        let link = NSAppleEventDescriptor::descriptorWithString(&NSString::from_str("dux://a?b=%20c"));
        assert_eq!(urls(&ffi::event_about(LINK, &link)), ["dux://a?b=%20c"]);

        let file = |path: &str| {
            NSAppleEventDescriptor::descriptorWithFileURL(&NSURL::fileURLWithPath(&NSString::from_str(path)))
        };
        assert_eq!(urls(&ffi::event_about(FILES, &file("/no such/a b"))), ["file:///no%20such/a%20b"]);
        let list = NSAppleEventDescriptor::listDescriptor();
        list.insertDescriptor_atIndex(&file("/no such/one"), 1);
        list.insertDescriptor_atIndex(&file("/no such/two"), 2);
        assert_eq!(urls(&ffi::event_about(FILES, &list)), ["file:///no%20such/one", "file:///no%20such/two"]);
    }
}
