//! `EffectCmd`: the pipelines behind `effect.wgsl`, and Qt's blur in numbers.

use dux_scene::{EffectCmd, Rect, Sampling};
use rune_gpu as gpu;

use super::damage::hash;
use super::flatten::{Flatten, Op, edges};
use super::images::View;
use super::quad::{self, QuadPipeline};
use crate::gpu::Gpu;

/// Levels of the blur pyramid, each half the size of the one before.
pub(crate) const LEVELS: usize = 6;

/// How much of the source and of each level goes into a blur of the radius in front. A level is a gaussian of
/// 0.9 times its texel in unscaled pixels: 1.8, 3.6, 7.2, 14.4 and 28.8. Fitted to the edges Qt 6 draws, to 1%.
/// Between them, how far such an edge takes from a tenth to nine tenths.
static BLUR: [Blur; 18] = [
    (0.0, 0.9, [1.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    (1.0, 1.75, [0.695, 0.305, 0.0, 0.0, 0.0, 0.0]),
    (2.0, 2.18, [0.635, 0.365, 0.0, 0.0, 0.0, 0.0]),
    (4.0, 3.2, [0.55, 0.337, 0.113, 0.0, 0.0, 0.0]),
    (6.0, 4.11, [0.436, 0.383, 0.181, 0.0, 0.0, 0.0]),
    (8.0, 4.87, [0.347, 0.411, 0.214, 0.028, 0.0, 0.0]),
    (10.0, 5.72, [0.271, 0.42, 0.229, 0.08, 0.0, 0.0]),
    (12.0, 6.53, [0.222, 0.405, 0.247, 0.126, 0.0, 0.0]),
    (16.0, 8.39, [0.157, 0.331, 0.295, 0.217, 0.0, 0.0]),
    (20.0, 11.22, [0.101, 0.237, 0.339, 0.253, 0.07, 0.0]),
    (24.0, 14.01, [0.046, 0.191, 0.332, 0.295, 0.136, 0.0]),
    (28.0, 17.05, [0.01, 0.133, 0.323, 0.32, 0.214, 0.0]),
    (32.0, 21.26, [0.0, 0.111, 0.24, 0.349, 0.251, 0.049]),
    (36.0, 25.13, [0.0, 0.072, 0.17, 0.391, 0.268, 0.099]),
    (40.0, 29.9, [0.0, 0.034, 0.157, 0.345, 0.306, 0.158]),
    (48.0, 39.02, [0.0, 0.0, 0.104, 0.259, 0.369, 0.268]),
    (56.0, 46.23, [0.0, 0.0, 0.057, 0.177, 0.394, 0.372]),
    (64.0, 54.67, [0.0, 0.0, 0.0, 0.151, 0.319, 0.53]),
];

/// How much wider `blurMultiplier` makes an edge for each 1. Fitted to Qt 6 for radii from 4 to 64.
const SPREAD: f64 = 0.89;

/// The weights of the source and of [`LEVELS`] levels, for a texture of `density` texels to an unscaled pixel.
fn weights(radius: f64, multiplier: f64, density: f64) -> [f32; 1 + LEVELS] {
    // With twice the texels each gaussian is a level further up.
    let mut shift = density.log2().round().clamp(0.0, 1.0);
    let mut r = (radius * density / shift.exp2()).clamp(0.0, 64.0);
    if r > 0.0 && multiplier > 0.0 {
        let mut edge = between(r, |b| b.0, |b| b.1) * (1.0 + SPREAD * multiplier);
        // So it is with twice the width.
        if shift == 0.0 && edge > BLUR[BLUR.len() - 1].1 {
            shift = 1.0;
            edge /= 2.0;
        }
        r = between(edge, |b| b.1, |b| b.0);
    }
    let (a, b, t) = around(r, |b| b.0);
    let t = t as f32;
    let mut out = [0.0; 1 + LEVELS];
    for k in 0..6 {
        let at = if k == 0 { 0 } else { k + shift as usize };
        out[at] = a.2[k] + (b.2[k] - a.2[k]) * t;
    }
    let sum: f32 = out.iter().sum();
    out.map(|w| w / sum)
}

type Blur = (f64, f64, [f32; 6]);

/// The rows of [`BLUR`] before and after `v` in a column, and how far it is from one to the other.
fn around(v: f64, of: impl Fn(&Blur) -> f64) -> (&'static Blur, &'static Blur, f64) {
    let i = BLUR.iter().position(|b| of(b) >= v).unwrap_or(BLUR.len() - 1).max(1);
    let (a, b) = (&BLUR[i - 1], &BLUR[i]);
    (a, b, ((v - of(a)) / (of(b) - of(a))).clamp(0.0, 1.0))
}

fn between(v: f64, of: impl Fn(&Blur) -> f64, to: impl Fn(&Blur) -> f64) -> f64 {
    let (a, b, t) = around(v, of);
    to(a) + (to(b) - to(a)) * t
}

fn levels_used(w: &[f32; 1 + LEVELS]) -> usize {
    w.iter().rposition(|w| *w > 0.0).unwrap_or(0)
}

pub(crate) struct EffectPipelines {
    down: gpu::RenderPipeline,
    draw: gpu::RenderPipeline,
    layout: gpu::BindGroupLayout,
}

impl EffectPipelines {
    /// `scene` is the layout of what quads have as their first group.
    pub fn new(device: &gpu::Device, scene: &gpu::BindGroupLayout) -> Self {
        let mut entries: Vec<_> = (0..8).map(quad::texture_entry).collect();
        entries.push(quad::sampler_entry(8));
        let layout = device
            .create_bind_group_layout(&gpu::BindGroupLayoutDescriptor { label: Some("dux effect"), entries: &entries });
        let module = quad::module(device, "dux effect", include_str!("effect.wgsl"));
        let make = |vs, fs, blend| {
            let strip = gpu::PrimitiveTopology::TriangleStrip;
            quad::pipeline(device, (&module, vs), (&module, fs), &[scene, &layout], &[], strip, blend)
        };
        Self {
            down: make("vs_down", "fs_down", None),
            draw: make("vs", "fs", Some(gpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING)),
            layout,
        }
    }

    fn bind(
        &self,
        g: &Gpu,
        source: &gpu::TextureView,
        levels: &[gpu::TextureView],
        mask: Option<&gpu::TextureView>,
        blank: &View,
    ) -> gpu::BindGroup {
        let view = |i: usize| match i {
            0 => source,
            7 => mask.unwrap_or(&blank.view),
            i => levels.get(i - 1).unwrap_or(&blank.view),
        };
        let mut entries: Vec<_> = (0..8)
            .map(|i| gpu::BindGroupEntry { binding: i as u32, resource: gpu::BindingResource::TextureView(view(i)) })
            .collect();
        entries.push(gpu::BindGroupEntry { binding: 8, resource: gpu::BindingResource::Sampler(&blank.sampler) });
        g.device.create_bind_group(&gpu::BindGroupDescriptor {
            label: Some("dux effect"),
            layout: &self.layout,
            entries: &entries,
        })
    }

    pub fn draw(
        &self,
        pass: &mut gpu::RenderPass<'_>,
        quads: &QuadPipeline,
        down: bool,
        group: &gpu::BindGroup,
        at: u32,
    ) {
        pass.set_pipeline(if down { &self.down } else { &self.draw });
        quads.set_scene(pass);
        pass.set_bind_group(1, group, &[]);
        pass.draw(0..4, at..at + 1);
    }
}

impl Flatten<'_> {
    pub(super) fn effect(&mut self, e: &EffectCmd) {
        if e.rect.is_empty() || self.m.inverse().is_none() {
            return;
        }
        let Some(source) = self.view(&e.source, Sampling::default()) else { return };
        let mask = e.mask.as_ref().and_then(|m| self.view(&m.source, Sampling::default()));
        let (w, h) = (f64::from(source.size.0), f64::from(source.size.1));
        let density = (w / e.rect.w * h / e.rect.h).sqrt();
        let near = weights(e.blur, e.blur_multiplier, density);
        let shadow = e.shadow.as_ref().filter(|s| s.opacity > 0.0 && s.scale > 0.0);
        let under = shadow.map_or([0.0; 1 + LEVELS], |s| weights(s.blur, e.blur_multiplier, density));
        let top = levels_used(&near).max(levels_used(&under));
        // Three gaussians out, in whole texels of the topmost level.
        let pad = if top > 0 && !e.repeats_edge { 3u32 << top } else { 0 };
        let reach = |w: &[f32; 1 + LEVELS]| match levels_used(w) {
            0 => 0.0,
            _ if e.repeats_edge => 0.0,
            n => f64::from(3u32 << n) / density,
        };

        let mut bounds = e.rect.inflate(reach(&near));
        if let Some(s) = shadow {
            let c = (e.rect.x + e.rect.w / 2.0, e.rect.y + e.rect.h / 2.0);
            let (sw, sh) = (e.rect.w * s.scale, e.rect.h * s.scale);
            let r = Rect::new(c.0 - sw / 2.0 + s.offset.x, c.1 - sh / 2.0 + s.offset.y, sw, sh);
            // A texel more, for the soft edge a scaled one has.
            bounds = bounds.union(r.inflate((reach(&under) + 1.0 / density) * s.scale));
        }
        if self.culled(self.m.map_rect(bounds)) {
            return;
        }
        let soft = !self.m.is_axis_aligned();
        if soft && top == 0 {
            let k = self.m.inverse().map_or(0.0, |i| i.0[0].hypot(i.0[2]).max(i.0[1].hypot(i.0[3])));
            bounds = bounds.inflate(k);
        }
        let levels = self.pyramid(&source, pad, top);
        let g = self.gpu;
        let (effects, blank) = (self.pipeline.later.effects(), self.images.blank_view());
        let group = effects.bind(g, &source.view, &levels, mask.as_ref().map(|m| &m.view), &blank);

        let [a, b, c, d, tx, ty] = self.m.0.map(|v| v as f32);
        let f = |v: f64| v as f32;
        let tint = e.colorization_color;
        let limits = e.mask.as_ref().map_or([0.0; 4], |m| {
            // The ramp starts and ends where it leaves the threshold in proportion.
            let band = |t: f32, s: f32| [t * (1.0 + s) - s, t * (1.0 + s)];
            let (low, high) = (band(m.threshold.0, m.spread.0), band(m.threshold.1, m.spread.1));
            [low[0], low[1], high[0], high[1]]
        });
        let masked = e.mask.as_ref().map_or(0.0, |m| if m.inverted { -1.0 } else { 1.0 });
        let mut params = [
            [a, b, c, d],
            [tx, ty, 0.0, 0.0],
            edges(e.rect),
            edges(bounds),
            self.clip.rect,
            [self.opacity, f32::from(soft), masked, self.clip.node as f32],
            [e.brightness, e.contrast, e.saturation, e.colorization],
            [tint.r, tint.g, tint.b, tint.a],
            [near[0], near[1], near[2], near[3]],
            [near[4], near[5], near[6], 0.0],
            [f(w), f(h), pad as f32, f32::from(e.repeats_edge)],
            [under[0], under[1], under[2], under[3]],
            [under[4], under[5], under[6], 0.0],
            // Qt leaves the alpha of the shadow's colour out.
            shadow.map_or([0.0; 4], |s| [s.color.r, s.color.g, s.color.b, s.opacity]),
            shadow.map_or([0.0; 4], |s| [f(s.offset.x), f(s.offset.y), f(s.scale), 0.0]),
            limits,
        ];
        let at = self.scene.paints.len() as u32;
        self.scene.paints.extend(params);
        // The clip's index says nothing. What it is like is noted elsewhere.
        params[5][3] = 0.0;
        self.note(hash(source.look(), bytemuck::cast_slice(&params)));
        self.note(mask.map_or(0, |m| m.look()));
        let area = self.reach(self.m.map_rect(bounds));
        self.push_step(Op::Effect { at, group, area }, area);
    }

    /// The levels up to `top`, drawn if the source changed.
    fn pyramid(&mut self, source: &View, pad: u32, top: usize) -> Vec<gpu::TextureView> {
        if top == 0 {
            return Vec::new();
        }
        let size = |k: usize| {
            let half = |v: u32| (v + 2 * pad).div_ceil(1 << k);
            (half(source.size.0), half(source.size.1))
        };
        let sizes: Vec<_> = (1..=top).map(size).collect();
        let (views, fresh) = self.images.pyramid(self.gpu, source, &sizes);
        if fresh {
            return views;
        }
        for (k, view) in views.iter().enumerate() {
            let from = if k == 0 { &source.view } else { &views[k - 1] };
            let blank = self.images.blank_view();
            let group = self.pipeline.later.effects().bind(self.gpu, from, &[], None, &blank);
            let at = self.scene.paints.len() as u32;
            // What brings the level before to 0.9 texels of this one, less what linear sampling adds.
            let sigma = if k == 0 { 1.604 } else { 1.389 };
            let offset = if k == 0 { -(pad as f32) } else { 0.0 };
            let to = sizes[k];
            self.scene.paints.push([to.0 as f32, to.1 as f32, sigma, f32::from(pad == 0)]);
            self.scene.paints.push([1.0, 1.0, offset, offset]);
            self.scene.pass_of(view.clone(), to, Op::Down { at, group });
        }
        views
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edge_width(w: &[f32; 1 + LEVELS]) -> f64 {
        const STEP: f64 = 0.01;
        let height = |x: f64| -> f64 {
            let gaussian = |(k, w): (usize, &f32)| {
                let sigma = if k == 0 { 0.35 } else { 0.9 * f64::from(1 << k) };
                f64::from(*w) * (-0.5 * (x / sigma).powi(2)).exp() / (sigma * std::f64::consts::TAU.sqrt())
            };
            w.iter().enumerate().map(gaussian).sum()
        };
        let mut covered = 0.5;
        let steps = (0..100_000).take_while(|i| {
            covered += height(f64::from(*i) * STEP) * STEP;
            covered < 0.9
        });
        2.0 * steps.count() as f64 * STEP
    }

    #[test]
    fn a_blur_adds_up() {
        for r in [0.0, 0.5, 3.0, 17.0, 32.0, 64.0, 200.0] {
            for density in [1.0, 1.5, 2.0, 3.0] {
                let w = weights(r, 0.0, density);
                assert!((w.iter().sum::<f32>() - 1.0).abs() < 1e-5 && w.iter().all(|w| *w >= 0.0), "{r} {w:?}");
            }
        }
        // The width from a tenth to nine tenths of Qt's edge.
        for (radius, multiplier, edge) in [(16.0, 1.0, 16.5), (32.0, 0.5, 31.3), (32.0, 1.0, 38.7), (64.0, 1.0, 100.0)]
        {
            let w = weights(radius, multiplier, 1.0);
            assert!((edge_width(&w) / edge - 1.0).abs() < 0.05, "{radius} {multiplier} {}", edge_width(&w));
        }
        assert_eq!(levels_used(&weights(0.0, 0.0, 1.0)), 0);
        assert_eq!((levels_used(&weights(8.0, 0.0, 1.0)), levels_used(&weights(8.0, 0.0, 2.0))), (3, 4));
    }
}
