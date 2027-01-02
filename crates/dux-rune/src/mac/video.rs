//! Pictures of a video, drawn from the memory that the decoder wrote them to.

use std::any::Any;
use std::cell::Cell;
use std::rc::Weak;

use dux_scene::VideoSurface;
use objc2_core_foundation::CFRetained;
use objc2_core_video::CVPixelBuffer;
use rune_media_surface::NativeSurface;
use rune_media_surface::native_surface::Format;
use rune_media_surface::native_surface::macos::PixelBuffer;

use super::{RunePlatform, ffi};
use crate::render::ExternalFrame;
use crate::render::planes::planes;

pub(super) struct Video {
    id: u64,
    platform: Weak<RunePlatform>,
    surface: NativeSurface,
    shown: Cell<u64>,
    /// Whether what it is drawn with is there.
    on: Cell<bool>,
}

impl Video {
    pub fn new(id: u64, platform: Weak<RunePlatform>) -> Self {
        Self { id, platform, surface: NativeSurface::new(), shown: Cell::new(0), on: Cell::new(false) }
    }
}

/// The picture, if it is one that can be drawn.
fn take(picture: Box<dyn Any>) -> Option<PixelBuffer> {
    let picture = picture.downcast::<CFRetained<CVPixelBuffer>>().ok()?;
    let picture = ffi::rune_buffer(&picture)?;
    // The tags of the video are for its planes, and some are refused. Decoded to BGRA it has the colours of any image.
    let plain = PixelBuffer::new_with_color(picture.clone(), Default::default()).ok()?;
    if plain.format() == Ok(Format::Bgra) {
        return Some(plain);
    }
    PixelBuffer::new(picture).ok().filter(|p| p.format().and_then(|f| planes(f, p.color()?)).is_ok())
}

/// Puts the picture where the next paint finds it.
fn push(surface: &NativeSurface, picture: Box<dyn Any>, number: u64) -> bool {
    take(picture).is_some_and(|p| surface.push(p, number).is_ok())
}

impl VideoSurface for Video {
    fn texture(&self) -> u64 {
        self.id
    }

    fn show(&self, picture: Box<dyn Any>) -> bool {
        let Some(p) = self.platform.upgrade() else { return false };
        let number = self.shown.get() + 1;
        if !push(&self.surface, picture, number) {
            return false;
        }
        self.shown.set(number);
        if !self.on.get() {
            self.on.set(p.set_external(self.id, Some(ExternalFrame::Surface(self.surface.clone()))).is_ok());
            return self.on.get();
        }
        p.external_changed(self.id);
        true
    }

    fn clear(&self) {
        self.surface.clear();
        if self.on.take()
            && let Some(p) = self.platform.upgrade()
            && let Err(e) = p.set_external(self.id, None)
        {
            p.complain(&e);
        }
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        self.clear()
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;
    use crate::Offscreen;
    use dux_scene::*;

    const NV12: u32 = u32::from_be_bytes(*b"420v");
    const P010: u32 = u32::from_be_bytes(*b"x420");
    const BGRA: u32 = u32::from_be_bytes(*b"BGRA");
    const SOURCE: TextureSource = TextureSource::External(1);

    fn frame(cmd: Cmd) -> Frame {
        Frame { list: Rc::new(DisplayList { cmds: vec![cmd] }), size: Size::new(8.0, 8.0), clear: Color::BLACK }
    }

    fn image() -> Frame {
        let r = Rect::new(0.0, 0.0, 8.0, 8.0);
        let sampling = Sampling::default();
        frame(Cmd::from(ImageCmd { source: SOURCE, src: r, dst: r, radii: [0.0; 4], sampling, tint: Color::WHITE }))
    }

    #[test]
    fn a_picture_is_drawn_where_it_is_and_let_go_of() {
        let (off, surface, frame) = (Offscreen::default(), NativeSurface::new(), image());
        let mut before = None;
        for (i, bgra) in [[10, 20, 200, 255], [90, 160, 30, 255], [0, 0, 255, 255]].into_iter().enumerate() {
            let buffer = ffi::filled_buffer(BGRA, 8, bgra, true);
            let held = buffer.clone();
            assert!(push(&surface, Box::new(buffer), i as u64 + 1));
            if i == 0 {
                off.set_external(1, Some(ExternalFrame::Surface(surface.clone()))).unwrap();
            }
            let [b, g, r, a] = bgra;
            assert_eq!(off.render(&frame, 1.0).unwrap().rgba[..4], [r, g, b, a]);
            before = Some(held);
        }
        // Also in a window where it stays the same.
        let mut window = None;
        for _ in 0..100 {
            off.render(&frame, 1.0).unwrap();
        }
        for _ in 0..100 {
            off.show(&mut window, &frame, 1.0).unwrap();
        }
        off.set_external(1, None).unwrap();
        surface.clear();
        assert!(off.render(&frame, 1.0).is_err());
        // What a decoder's pool waits for.
        assert_eq!(before.unwrap().retain_count(), 1);
    }

    #[test]
    fn planes_become_colours_in_images_and_effects() {
        let (off, surface) = (Offscreen::default(), NativeSurface::new());
        off.set_external(1, Some(ExternalFrame::Surface(surface.clone()))).unwrap();
        let whole = Rect::new(0.0, 0.0, 8.0, 8.0);
        let effect = frame(Cmd::from(EffectCmd::new(SOURCE, whole)));
        // Of BT.601, which small pictures without a tag are taken for.
        let colours =
            [([81, 90, 240, 0], [255, 0, 0]), ([41, 240, 110, 0], [0, 0, 255]), ([235, 128, 128, 0], [255; 3])];
        for (i, (yuv, want)) in colours.into_iter().enumerate() {
            assert!(push(&surface, Box::new(ffi::filled_buffer(NV12, 8, yuv, true)), i as u64 + 1));
            for frame in [&image(), &effect, &effect] {
                let got = off.render(frame, 1.0).unwrap().rgba;
                for px in got.as_chunks::<4>().0 {
                    assert!(px.iter().zip(want).all(|(g, w): (&u8, u8)| g.abs_diff(w) <= 2), "{px:?} for {want:?}");
                }
            }
        }
    }

    #[test]
    fn what_cannot_be_drawn_is_refused() {
        let surface = NativeSurface::new();
        assert!(!push(&surface, Box::new(()), 1));
        assert!(!push(&surface, Box::new(ffi::filled_buffer(P010, 8, [0; 4], true)), 1));
        assert!(!push(&surface, Box::new(ffi::filled_buffer(BGRA, 8, [0; 4], false)), 1));
    }
}
