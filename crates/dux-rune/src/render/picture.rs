//! Frames without a window, drawn as a window draws them: each in part, into images that take turns.

use dux_scene::Frame;
use rune_render_core::offscreen::Offscreen;

use super::{Kept, Painter, Region};
use crate::gpu::FORMAT;

/// What a window would show, if there were one.
pub struct Picture {
    kept: Kept,
    images: [Offscreen; 2],
    size: (u32, u32),
    turns: usize,
}

impl Painter {
    /// Draws the next frame of a window. Gives what could not be drawn, and where it drew.
    pub fn show(&mut self, on: &mut Option<Picture>, frame: &Frame, scale: f64) -> (Vec<String>, Region) {
        let size = ((frame.size.w * scale) as u32, (frame.size.h * scale) as u32);
        let new = || {
            let images = [(); 2].map(|()| Offscreen::with_format(&self.gpu.device, size.0, size.1, FORMAT));
            Picture { kept: Kept::default(), images, size, turns: 0 }
        };
        let picture = on.take().filter(|p| p.size == size).unwrap_or_else(new);
        let p = on.insert(picture);
        self.prepare(frame, scale, size);
        self.compare(&mut p.kept, size, frame.clear);
        if p.kept.is_shown() {
            return (self.draw(None, |_| {}), Region::default());
        }
        p.turns += 1;
        let region = p.kept.draw(Some((p.turns % 2, true)));
        let problems = self.draw(Some((&p.images[p.turns % 2].view, &region)), |_| {});
        p.kept.show();
        (problems, region)
    }

    /// As [`Painter::show`]. Tells where the frame comes out another way for having been drawn after others.
    pub fn check(&mut self, on: &mut Option<Picture>, frame: &Frame, scale: f64) -> Result<(), String> {
        let (_, region) = self.show(on, frame, scale);
        let Some(t) = on else { return Ok(()) };
        let size = t.size;
        if self.restless() || region.covers(size) || region.is_empty() {
            return Ok(());
        }
        let image = &t.images[t.turns % 2];
        let mut copy = self.gpu.device.create_command_encoder(&Default::default());
        image.copy(&mut copy);
        self.gpu.queue.submit([copy.finish()]);
        let part = image.read(&self.gpu.device);
        if t.turns % 4 < 2 {
            // The textures it uses were drawn in part as well.
            self.parts.images.forget_drawn();
        }
        self.prepare(frame, scale, size);
        self.draw(Some((&image.view, &Region::whole(size))), |e| image.copy(e));
        let whole = image.read(&self.gpu.device);
        let mut off = [u32::MAX, u32::MAX, 0, 0];
        for (i, (a, b)) in part.iter().zip(&whole).enumerate() {
            if a.abs_diff(*b) > 1 {
                let (x, y) = (i as u32 / 4 % size.0, i as u32 / 4 / size.0);
                off = [off[0].min(x), off[1].min(y), off[2].max(x + 1), off[3].max(y + 1)];
            }
        }
        if off[2] == 0 {
            Ok(())
        } else {
            Err(format!("a frame drawn in {region:?} differs from a whole one in {off:?}"))
        }
    }
}
