//! File dialogs.

use std::cell::Cell;
use std::path::PathBuf;

use block2::RcBlock;
use dux_scene::{FileDialog, FileDialogKind};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSModalResponseOK, NSOpenPanel, NSPopUpButton, NSSavePanel, NSView, NSWindow};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize, NSString, NSURL};

use super::ffi::{self, Target};

type Done = Box<dyn FnOnce(Option<Vec<PathBuf>>)>;

/// `on` is the window it is attached to. `picked` hears of another filter.
pub(crate) fn open(
    mtm: MainThreadMarker,
    spec: &FileDialog,
    on: Option<&NSWindow>,
    picked: impl Fn(usize) + 'static,
    done: impl FnOnce(Option<Vec<PathBuf>>) + 'static,
) {
    let open = (spec.kind != FileDialogKind::Save).then(|| NSOpenPanel::openPanel(mtm));
    let panel: Retained<NSSavePanel> = match &open {
        Some(o) => o.clone().into_super(),
        None => NSSavePanel::savePanel(mtm),
    };
    if let Some(o) = &open {
        o.setCanChooseFiles(spec.kind != FileDialogKind::Folder);
        o.setCanChooseDirectories(spec.kind == FileDialogKind::Folder);
        o.setAllowsMultipleSelection(spec.kind == FileDialogKind::OpenMany);
    } else {
        panel.setNameFieldStringValue(&NSString::from_str(&spec.name));
    }
    panel.setCanCreateDirectories(true);
    if !spec.title.is_empty() {
        let title = NSString::from_str(&spec.title);
        panel.setTitle(Some(&title));
        if on.is_some() {
            // A sheet has no title bar.
            panel.setMessage(Some(&title));
        }
    }
    if let Some(folder) = &spec.folder {
        panel.setDirectoryURL(Some(&NSURL::fileURLWithPath(&NSString::from_str(&folder.to_string_lossy()))));
    }
    if !spec.accept.is_empty() {
        panel.setPrompt(Some(&NSString::from_str(&spec.accept)));
    }
    let first = spec.filter.min(spec.filters.len().saturating_sub(1));
    if let Some((_, patterns)) = spec.filters.get(first) {
        allow(&panel, patterns);
    }
    let list = (spec.filters.len() > 1).then(|| filter_list(mtm, &panel, &spec.filters, first, picked));
    let shown = panel.clone();
    spec.link.on_close(move || ffi::cancel(&shown));
    let link = spec.link.clone();
    let done = Cell::new(Some(Box::new(done) as Done));
    let asked = panel.clone();
    let answered = RcBlock::new(move |answer| {
        // The list only holds its target weakly.
        let _ = &list;
        link.closed();
        let urls: Vec<_> = match &open {
            Some(o) => o.URLs().to_vec(),
            None => asked.URL().into_iter().collect(),
        };
        let paths = urls.iter().filter_map(|u| u.path()).map(|p| PathBuf::from(p.to_string())).collect();
        if let Some(done) = done.take() {
            done((answer == NSModalResponseOK).then_some(paths));
        }
    });
    match on {
        Some(w) => panel.beginSheetModalForWindow_completionHandler(w, &answered),
        None => panel.beginWithCompletionHandler(&answered),
    }
}

/// A list to pick a filter from, below the files as in Qt.
fn filter_list(
    mtm: MainThreadMarker,
    panel: &Retained<NSSavePanel>,
    filters: &[(String, Vec<String>)],
    first: usize,
    picked: impl Fn(usize) + 'static,
) -> Retained<Target> {
    const WIDTH: f64 = 250.0;
    let frame = |x, y, w, h| NSRect::new(NSPoint::new(x, y), NSSize::new(w, h));
    let list = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), frame(20.0, 8.0, WIDTH, 26.0), false);
    for (name, patterns) in filters {
        // Adding one takes away another of the same title, and no label is a blank.
        list.addItemWithTitle(&NSString::from_str(" "));
        if let Some(item) = list.lastItem() {
            item.setTitle(&NSString::from_str(&label(name, patterns)));
        }
    }
    list.selectItemAtIndex(first as isize);
    let (filters, weak) = (filters.to_vec(), objc2::rc::Weak::from_retained(panel));
    let target = Target::new(mtm, move |sender| {
        let n = sender.and_then(|s| s.downcast_ref::<NSPopUpButton>()).map_or(-1, |l| l.indexOfSelectedItem());
        let Some(n) = usize::try_from(n).ok().filter(|n| *n < filters.len()) else { return };
        if let Some(panel) = weak.load() {
            allow(&panel, &filters[n].1);
        }
        picked(n);
    });
    ffi::wire_control(&list, &target);
    let around = NSView::initWithFrame(NSView::alloc(mtm), frame(0.0, 0.0, WIDTH + 40.0, 42.0));
    around.addSubview(&list);
    panel.setAccessoryView(Some(&around));
    if let Some(open) = panel.downcast_ref::<NSOpenPanel>() {
        open.setAccessoryViewDisclosed(true);
    }
    target
}

fn label(name: &str, patterns: &[String]) -> String {
    match (name, patterns.join(" ")) {
        ("", patterns) => patterns,
        (name, patterns) => format!("{name} ({patterns})"),
    }
}

fn allow(panel: &NSSavePanel, patterns: &[String]) {
    let ends = extensions(patterns).map(|ends| {
        let ends: Vec<_> = ends.iter().map(|e| NSString::from_str(e)).collect();
        NSArray::from_retained_slice(&ends)
    });
    // Its successor wants types registered with the system, which a pattern needn't have.
    #[expect(deprecated)]
    panel.setAllowedFileTypes(ends.as_deref());
}

/// `None` where a pattern takes files of any extension.
fn extensions(patterns: &[String]) -> Option<Vec<&str>> {
    let ends: Option<Vec<_>> = patterns
        .iter()
        .map(|p| p.rsplit_once('.').map(|(_, end)| end).filter(|e| !e.is_empty() && !e.contains(['*', '?', '['])))
        .collect();
    ends.filter(|e| !e.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_become_extensions() {
        let f = |p: &[&str]| p.iter().map(|p| p.to_string()).collect::<Vec<_>>();
        assert_eq!(extensions(&f(&["*.png", "*.tar.gz"])).unwrap(), ["png", "gz"]);
        assert!(extensions(&f(&["*.png", "*"])).is_none());
        assert!(extensions(&f(&["*.*"])).is_none() && extensions(&[]).is_none());
    }

    #[test]
    fn filters_read_as_they_were_written() {
        let all = ["*.png".to_owned(), "*.jpg".to_owned()];
        assert_eq!((label("Pictures", &all), label("", &all)), ("Pictures (*.png *.jpg)".into(), "*.png *.jpg".into()));
    }
}
