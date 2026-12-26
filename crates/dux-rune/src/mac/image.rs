//! Pixels as AppKit images, by way of a TIFF, whose bytes need no pointers.

use dux_scene::{Pixels, Rect, Size};
use objc2::AllocAnyThread;
use objc2::rc::Retained;
use objc2_app_kit::NSImage;
use objc2_foundation::{NSData, NSSize};

pub(crate) fn image(p: &Pixels, size: NSSize) -> Option<Retained<NSImage>> {
    let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(&tiff(p)))?;
    image.setSize(size);
    Some(image)
}

/// Opaque inside the rectangles, at one pixel to a point.
pub(crate) fn mask(region: &[Rect], size: Size) -> Option<Retained<NSImage>> {
    let (w, h) = (size.w.round().max(1.0) as usize, size.h.round().max(1.0) as usize);
    let mut rgba = vec![0; w * h * 4];
    for r in region {
        let clamp = |v: f64, to: usize| (v.round().max(0.0) as usize).min(to);
        let (from, to) = (clamp(r.x, w), clamp(r.right(), w));
        for y in clamp(r.y, h)..clamp(r.bottom(), h) {
            rgba[(y * w + from) * 4..(y * w + to.max(from)) * 4].fill(255);
        }
    }
    image(&Pixels { width: w as u32, height: h as u32, rgba: rgba.into() }, NSSize::new(w as f64, h as f64))
}

/// Uncompressed, one strip, with premultiplied alpha.
pub(crate) fn tiff(p: &Pixels) -> Vec<u8> {
    const SHORT: u16 = 3;
    const LONG: u16 = 4;
    let tags: [(u16, u16, u32, u32); 11] = [
        (256, LONG, 1, p.width),
        (257, LONG, 1, p.height),
        // Four samples of 8 bits, listed after the tags.
        (258, SHORT, 4, 8 + 2 + 11 * 12 + 4),
        (259, SHORT, 1, 1),
        (262, SHORT, 1, 2),
        (273, LONG, 1, 8 + 2 + 11 * 12 + 4 + 8),
        (277, SHORT, 1, 4),
        (278, LONG, 1, p.height),
        (279, LONG, 1, p.rgba.len() as u32),
        (284, SHORT, 1, 1),
        (338, SHORT, 1, 1),
    ];
    let mut out = b"II*\0\x08\0\0\0\x0b\0".to_vec();
    for (tag, kind, count, value) in tags {
        out.extend(tag.to_le_bytes());
        out.extend(kind.to_le_bytes());
        out.extend(count.to_le_bytes());
        out.extend(value.to_le_bytes());
    }
    out.extend([0; 4]);
    out.extend([8, 0].repeat(4));
    out.extend(&p.rgba[..]);
    out
}
