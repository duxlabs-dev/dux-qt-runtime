//! Text whose scale changes from frame to frame, drawn from the masks of one size.
//!
//! Each new size would have all its glyphs rasterized for a single frame. Qt draws from distance fields, which any
//! size shares. Here a text that shows up in a scale it didn't have before is drawn as it rests, stretched, and as it
//! should be once it is asked for in the same scale again.

use std::cell::Cell;

use dux_scene::TextCmd;
use rune_paint::{Instance, KIND_GLYPH};

use super::emit::{KIND_FRINGED, Painter};
use super::layout::Layout;

/// How many scales a text is known in: the same layout may show in several places at once.
const KNOWN: usize = 4;
/// Masks are enlarged up to this much, and shrunk to half of it.
const LARGEST: f64 = 1.25;

/// The scales a text was drawn in last, the latest first, and in which paint each was new.
#[derive(Default)]
pub(super) struct Scales(Cell<[(f32, u32); KNOWN]>);

impl Scales {
    /// Whether `scale` is one the text doesn't rest in, as far as is known in paint `now`.
    fn moving(&self, scale: f64, now: u32) -> bool {
        let mut all = self.0.get();
        let k = scale as f32;
        let first = all[0].0 == 0.0;
        let at = all.iter().position(|s| s.0 == k);
        let since = match at {
            Some(i) => all[i].1,
            // Nothing says that a text drawn for the first time moves.
            None if first => 0,
            None => now,
        };
        all[..=at.unwrap_or(KNOWN - 1)].rotate_right(1);
        all[0] = (k, since);
        self.0.set(all);
        since == now
    }
}

/// The scale whose masks stand in for those of `scale`: that of the window, or a power of two from it.
fn nearest(scale: f64, window: f64) -> f64 {
    window * (scale / window / LARGEST).log2().ceil().exp2()
}

impl Painter {
    /// The scale of the masks to draw `l` from in `scale`, unless that is `scale` itself.
    pub fn stretched_from(&mut self, l: &Layout, scale: f64, window: f64) -> Option<f64> {
        if !l.scales.moving(scale, self.paint) {
            return None;
        }
        let from = nearest(scale, window);
        if from == scale {
            return None;
        }
        self.restless = true;
        Some(from)
    }

    /// As [`Painter::emit`], with the picture of the text in scale `from` stretched to that of `at`.
    pub fn emit_stretched(
        &mut self,
        l: &Layout,
        cmd: &TextCmd,
        ((k, x, y), from): ((f64, f64, f64), f64),
        clip: [f32; 4],
        opacity: f32,
        out: &mut Vec<Instance>,
    ) {
        let (zoom, x, y) = ((k / from) as f32, x as f32, y as f32);
        let start = out.len();
        let within = [clip[0] - x, clip[1] - y, clip[2] - x, clip[3] - y].map(|v| v / zoom);
        self.emit(l, 0..l.lines.len(), cmd, (from, 0.0, 0.0), within, opacity, out);
        for i in &mut out[start..] {
            let [left, top, w, h] = i.rect;
            if [KIND_GLYPH, KIND_FRINGED].contains(&i.params[1]) {
                (i.uv[2], i.uv[3]) = (w, h);
            }
            i.rect = [x + left * zoom, y + top * zoom, w * zoom, h * zoom];
            i.clip = clip;
        }
    }
}

#[cfg(test)]
mod tests;
