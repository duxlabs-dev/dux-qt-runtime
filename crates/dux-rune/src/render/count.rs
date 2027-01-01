//! What a paint makes the GPU shade, counted from what is drawn: the same on every machine, unlike a time.

use std::fmt;

use rune_paint::KIND_RECT;

use super::batch::{Area, size};
use super::cover::meeting as cut;
use super::flatten::{Op, Scene, Target};
use super::parked::Kind;
use super::quad;

/// Pixels, summed over the passes of a paint. What several things cover counts for each.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shaded {
    /// Of the frame's own target, and of the textures drawn on the way to it.
    pub frame: u64,
    pub textures: u64,
    pub cleared: u64,
    /// Read and blended with what is there.
    pub blended: u64,
    /// The part of those that covers all below it, so that blending was of no use.
    pub opaque: u64,
    /// Written as they are.
    pub plain: u64,
    /// By blurs and effects, which read several texels for each.
    pub effects: u64,
}

impl Shaded {
    pub(super) fn of(scene: &Scene) -> Self {
        let mut all = Self::default();
        for p in &scene.passes {
            let whole = u64::from(p.size.0) * u64::from(p.size.1);
            match p.target {
                Target::Frame => all.frame += whole,
                Target::Texture(_) => all.textures += whole,
            }
            all.cleared += if p.part.is_none() { whole } else { 0 };
            let mut within = [0.0, 0.0, p.size.0 as f32, p.size.1 as f32];
            for (cut, op) in p.draws() {
                if let Some([x, y, w, h]) = cut {
                    within = [x, y, x + w, y + h].map(|v| v as f32);
                }
                all.add(op, within, scene);
            }
        }
        all
    }

    fn add(&mut self, op: &Op, whole: Area, scene: &Scene) {
        let range = op.range();
        let range = range.start as usize..range.end as usize;
        let mut blended = |r: Area, opaque: bool| {
            let n = size(cut(r, whole)) as u64;
            self.blended += n;
            self.opaque += if opaque { n } else { 0 };
        };
        match op {
            Op::Rune { .. } => {
                for i in &scene.drawn.instances[range] {
                    if let Some(r) = i.quad_bounds() {
                        blended(cut(r, i.clip), i.params[1] == KIND_RECT && i.fill[3] == 1.0);
                    }
                }
            }
            Op::Quads { .. } => {
                for q in &scene.drawn.quads[range] {
                    blended(cut(q.area(), q.clip), q.refs[0] == quad::RECT && q.refs[1] == 0 && q.fill[3] == 1.0);
                }
            }
            Op::Fills { opaque, .. } => {
                for f in &scene.drawn.fills[range] {
                    let n = size(cut(f.area(), whole)) as u64;
                    *if *opaque { &mut self.plain } else { &mut self.blended } += n;
                }
            }
            Op::Glyphs { .. } => {
                scene.drawn.glyphs[range].iter().for_each(|g| blended(g.rect.map(f32::from), false));
            }
            Op::Shader { .. } => blended(whole, false),
            Op::Effect { area, .. } => self.effects += size(cut(*area, whole)) as u64,
            Op::Parked(p) => {
                let n = p.pixels(whole) as u64;
                *if p.kind == (Kind::Fills { opaque: true }) { &mut self.plain } else { &mut self.blended } += n;
            }
            Op::Kept(_) | Op::Shows(_) => {}
            Op::Down { .. } => self.effects += size(whole) as u64,
        }
    }
}

impl fmt::Display for Shaded {
    /// `name=pixels`, for scripts.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { frame, textures, cleared, blended, opaque, plain, effects } = self;
        write!(f, "frame={frame} textures={textures} cleared={cleared} blended={blended} opaque={opaque} ")?;
        write!(f, "plain={plain} effects={effects}")
    }
}
