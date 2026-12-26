//! Icons by freedesktop name, drawn with the system's symbols.

use std::sync::atomic::{AtomicBool, Ordering};

use dux_scene::{Pixels, ThemeIcons};
use objc2::rc::{Retained, autoreleasepool};
use objc2_app_kit::{NSGraphicsContext, NSImage, NSImageSymbolConfiguration, NSImageSymbolScale};
use objc2_core_graphics::{CGDataProvider, CGImage};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use super::{ffi, symbols::SYMBOLS};

pub(crate) struct Icons {
    /// Icons have the colour of text, which other threads can't ask for.
    dark: AtomicBool,
}

/// Text is this opaque in both looks.
const OPACITY: f64 = 0.85;

impl Icons {
    pub fn new(dark: bool) -> Self {
        Self { dark: AtomicBool::new(dark) }
    }

    pub fn set_dark(&self, dark: bool) {
        self.dark.store(dark, Ordering::Relaxed);
    }
}

fn symbol(name: &str) -> Option<Retained<NSImage>> {
    let named = |s: &str| NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(s), None);
    match SYMBOLS.binary_search_by(|s| s.0.cmp(name)) {
        Ok(found) => SYMBOLS[found].1.iter().find_map(|s| named(s)),
        // Qt takes a symbol's own name too.
        Err(_) => named(name),
    }
}

/// Where a picture of `size` goes in one of `width` by `height`: as large as fits, in whole pixels, in the middle.
fn place(size: NSSize, width: u32, height: u32) -> NSRect {
    let (w, h) = (f64::from(width), f64::from(height));
    let scale = (w / size.width).min(h / size.height);
    // A hair more, so that 128 / 19 * 19 isn't cut to 127.
    let fit = |v: f64| (v * scale + 0.001).floor().max(1.);
    let (fw, fh) = (fit(size.width), fit(size.height));
    // One that fills the picture both ways is a pixel up and left in Qt.
    let at = if (fw, fh) == (w, h) { (-1., 1.) } else { (((w - fw) / 2.).ceil(), ((h - fh) / 2.).floor()) };
    NSRect::new(NSPoint::new(at.0, at.1), NSSize::new(fw, fh))
}

impl ThemeIcons for Icons {
    fn has(&self, name: &str) -> bool {
        autoreleasepool(|_| symbol(name).is_some())
    }

    fn draw(&self, name: &str, width: u32, height: u32) -> Option<Pixels> {
        let dark = self.dark.load(Ordering::Relaxed);
        let mut rgba = autoreleasepool(|_| coverage(name, width, height))?;
        for pixel in rgba.as_chunks_mut::<4>().0 {
            let alpha = (f64::from(pixel[3]) * OPACITY).round() as u8;
            // White or black, with premultiplied alpha.
            let ink = if dark { alpha } else { 0 };
            *pixel = [ink, ink, ink, alpha];
        }
        Some(Pixels { width, height, rgba: rgba.into() })
    }
}

/// The symbol in any colour, as four bytes a pixel of which the last is right.
fn coverage(name: &str, width: u32, height: u32) -> Option<Vec<u8>> {
    let plain = symbol(name)?;
    // One drawing for all sizes, as Qt has it. In more than one colour, screens would get a translucent layer.
    let config = NSImageSymbolConfiguration::configurationWithPointSize_weight_scale(
        48.,
        ffi::regular_weight(),
        NSImageSymbolScale::Large,
    )
    .configurationByApplyingConfiguration(&NSImageSymbolConfiguration::configurationPreferringMonochrome());
    let drawn = plain.imageWithSymbolConfiguration(&config)?;
    let bitmap = ffi::bitmap(width, height)?;
    let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&bitmap)?;
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(&context));
    drawn.drawInRect(place(plain.size(), width, height));
    NSGraphicsContext::restoreGraphicsState_class();
    let bytes = CGDataProvider::data(CGImage::data_provider(bitmap.CGImage().as_deref()).as_deref())?.to_vec();
    (bytes.len() == width as usize * height as usize * 4).then_some(bytes)
}

#[test]
fn draws_symbols() {
    let icons = Icons::new(true);
    assert!(!icons.has("no-such-icon") && icons.draw("no-such-icon", 16, 16).is_none());
    assert!(icons.has("folder.fill"));
    // The box of the picture, as Qt draws it.
    let glyph = |name: &str, side: u32| {
        let p = icons.draw(name, side, side).unwrap();
        let shown = |i: &usize| p.rgba[i * 4 + 3] > 39;
        let at = |of: fn(usize, usize) -> usize| {
            let all = (0..(side * side) as usize).filter(shown).map(|i| of(i, side as usize));
            all.clone().max().unwrap() - all.min().unwrap() + 1
        };
        (at(|i, side| i % side), at(|i, side| i / side))
    };
    assert_eq!([16, 32, 64, 128].map(|s| glyph("folder", s)), [(12, 9), (26, 19), (52, 39), (104, 80)]);
    assert_eq!([16, 32, 64, 128].map(|s| glyph("user-trash", s)), [(12, 14), (24, 28), (48, 56), (96, 112)]);
    let strongest = || {
        let p = icons.draw("folder", 32, 32).unwrap();
        p.rgba.as_chunks::<4>().0.iter().copied().max_by_key(|p| p[3]).unwrap()
    };
    assert_eq!(strongest(), [217; 4]);
    icons.set_dark(false);
    assert_eq!(strongest(), [0, 0, 0, 217]);
    let version = std::process::Command::new("sw_vers").arg("-productVersion").output().unwrap().stdout;
    // The version the table was made on. Older ones lack some symbols.
    if String::from_utf8(version).unwrap().split('.').next().unwrap().parse::<u32>().unwrap() >= 27 {
        let missing: Vec<_> = SYMBOLS.iter().filter(|s| !icons.has(s.0)).map(|s| s.0).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }
}
