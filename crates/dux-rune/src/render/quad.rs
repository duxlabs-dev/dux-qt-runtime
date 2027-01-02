//! The pipeline behind `quad.wgsl`, and the buffers a frame fills for it.

use std::num::NonZeroU64;

use bytemuck::{Pod, Zeroable};
use dux_scene::{Affine, HdrCurve, Primaries, Rect};
use rune_gpu as gpu;
use rune_paint::Instance;

use super::batch::{Area, Drawn};
use super::cover::meeting;
use super::flatten::{Scene, edges};
use super::later::Later;
use super::parked::{Kind, Parked};
use super::planes::{Depth, Planes};
use super::ring::Ring;
use crate::gpu::{FORMAT, Gpu};

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct Quad {
    pub m: [f32; 4],
    pub rect: [f32; 4],
    pub radii: [f32; 4],
    pub fill: [f32; 4],
    pub border: [f32; 4],
    pub uv: [f32; 4],
    pub params: [f32; 4],
    pub clip: [f32; 4],
    pub refs: [u32; 4],
}

pub(crate) const RECT: u32 = 0;
pub(crate) const SHADOW: u32 = 1;
pub(crate) const IMAGE: u32 = 2;
pub(crate) const MASK: u32 = 3;
/// An image in [`super::planes`].
pub(crate) const VIDEO: u32 = 4;
/// One in HDR. How it is written down is in the bits above [`KIND`].
pub(crate) const HDR: u32 = 5;
const KIND: u32 = 15;
/// As [`VIDEO`], with ten bits to a channel.
pub(crate) const VIDEO_TEN: u32 = 6;
/// A straight line, along x.
pub(crate) const LINE: u32 = 7;

/// Which fragment shader draws a quad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Look {
    Any,
    /// Only an upright image that nothing but its box and the clip's bounds cuts.
    Plain,
    /// Only [`HDR`].
    Hdr,
}

impl Quad {
    pub fn look(&self) -> Look {
        let [kind, _, clip, soft] = self.refs;
        let bare = [clip, soft] == [0, 0] && self.radii == [0.0; 4] && self.m[1] == 0.0 && self.m[2] == 0.0;
        match kind & KIND {
            HDR => Look::Hdr,
            IMAGE if bare => Look::Plain,
            _ => Look::Any,
        }
    }

    /// The whole pixels that a video leaves nothing to see of below it.
    pub fn hides(&self) -> Option<Area> {
        let [kind, _, clip, soft] = self.refs;
        let sharp = matches!(kind & KIND, VIDEO | VIDEO_TEN | HDR)
            && [clip, soft] == [0, 0]
            && self.radii == [0.0; 4]
            && self.m[1] == 0.0;
        let [x0, y0, x1, y1] = meeting(self.area(), self.clip);
        (sharp && self.m[2] == 0.0 && self.fill[3] == 1.0).then(|| [x0.ceil(), y0.ceil(), x1.floor(), y1.floor()])
    }

    /// The box it draws into, before any clip. `m` is its own transform as it came.
    pub fn reach(&self, m: Affine) -> Rect {
        let r = self.rect.map(f64::from);
        let soft = if self.refs[0] == SHADOW { f64::from(self.params[3]) * 3.0 } else { 0.0 };
        m.map_rect(Rect::new(r[0], r[1], r[2] - r[0], r[3] - r[1]).inflate(soft))
    }

    /// As [`Quad::reach`], in device pixels.
    pub fn area(&self) -> Area {
        if self.refs[0] == MASK {
            return self.rect;
        }
        let ([a, b, c, d], [x, y, ..]) = (self.m, self.params);
        edges(self.reach(Affine([a, b, c, d, x, y].map(f64::from))))
    }

    /// Makes an image one in planes.
    pub fn set_planes(&mut self, planes: Option<Planes>) {
        if let Some(p) = planes {
            self.refs[0] = if p.depth == Depth::Ten { VIDEO_TEN } else { VIDEO };
            self.border = p.chroma;
            [self.params[2], self.params[3]] = p.luma;
        }
        if let Some(Planes { hdr: Some(hdr), depth, .. }) = planes {
            let (curve, most) = match hdr.curve {
                HdrCurve::Pq => (0, 10000.0),
                HdrCurve::Hlg => (1, 1000.0),
            };
            let primaries = match hdr.primaries {
                Primaries::Bt709 => 0,
                Primaries::P3 => 1,
                Primaries::Bt2020 => 2,
            };
            // Below what becomes white there is nothing to bring down.
            let peak = hdr.peak.filter(|p| *p > 0.0).unwrap_or(1000.0).clamp(203.0, most) as u32;
            self.refs[0] = HDR | u32::from(depth == Depth::Ten) << 4 | curve << 5 | primaries << 6 | peak << 8;
        }
    }
}

/// A box of one colour on whole pixels, cut to its clip.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct Fill {
    /// Left, top, right, bottom.
    pub rect: [i16; 4],
    pub color: [u16; 4],
}

impl Fill {
    /// The part of `rect` in `clip`, if there is any.
    pub fn new(rect: Area, color: [u16; 4], clip: Area) -> Option<Self> {
        let r = meeting(rect, clip);
        (r[0] < r[2] && r[1] < r[3]).then(|| Self { rect: r.map(|v| v as i16), color })
    }

    pub fn cut(&self, to: Area) -> Option<Self> {
        Self::new(self.area(), self.color, to)
    }

    pub fn area(&self) -> Area {
        self.rect.map(f32::from)
    }

    pub fn is_opaque(&self) -> bool {
        self.color[3] == u16::MAX
    }
}

/// A glyph on whole pixels. Windows are full of them, so it is small.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct Glyph {
    /// Cut to the clip: left, top, right, bottom.
    pub rect: [i16; 4],
    pub fill: [u16; 4],
    /// From a pixel to its texel, or the halves of a place in the paints, the lower one first.
    pub uv: [i16; 2],
    /// The clip node, the exponent of the coverage where that isn't 1, and whether it is [`STRETCHED`].
    pub clip: u32,
}

/// The paints tell where the glyph's texels go.
const STRETCHED: u32 = 1 << 31;
/// The bits of the clip node. That many it never is.
pub(crate) const NODE: u32 = 0xffff;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct ClipNode {
    pub m: [f32; 4],
    pub t: [f32; 4],
    pub rect: [f32; 4],
    pub radii: [f32; 4],
}

/// Of a colour, premultiplied.
pub(crate) fn ink(premultiplied: [f32; 4]) -> [u16; 4] {
    premultiplied.map(|v| (v * 65535.0).round() as u16)
}

impl Glyph {
    /// The texels from `at` on in the box `[x, y, w, h]`, if any of it is in `clip`.
    pub fn cut([x, y, w, h]: [f32; 4], at: [f32; 2], fill: [u16; 4], clip: [f32; 4], node: u32) -> Option<Self> {
        let rect = [x.max(clip[0]), y.max(clip[1]), (x + w).min(clip[2]), (y + h).min(clip[3])];
        (rect[0] < rect[2] && rect[1] < rect[3]).then(|| Self {
            rect: rect.map(|v| v as i16),
            fill,
            uv: [(at[0] - x) as i16, (at[1] - y) as i16],
            clip: node,
        })
    }

    /// One that isn't stretched, whole pixels away and in another clip.
    #[cfg(feature = "native")]
    pub fn moved(&self, [x, y]: [f32; 2], opacity: f32, clip: Area, node: u32) -> Option<Self> {
        let [x0, y0, x1, y1] = self.rect.map(f32::from);
        let rect = meeting([x0 + x, y0 + y, x1 + x, y1 + y], clip);
        (rect[0] < rect[2] && rect[1] < rect[3]).then(|| Self {
            rect: rect.map(|v| v as i16),
            fill: if opacity == 1.0 { self.fill } else { self.fill.map(|v| (f32::from(v) * opacity).round() as u16) },
            uv: [self.uv[0].wrapping_sub(x as i16), self.uv[1].wrapping_sub(y as i16)],
            clip: self.clip | node,
        })
    }

    /// One that isn't stretched, `by` times as large and then moved.
    #[cfg(feature = "native")]
    pub fn grown(
        &self,
        by: f32,
        [x, y]: [f32; 2],
        opacity: f32,
        clip: Area,
        node: u32,
        paints: &mut Vec<[f32; 4]>,
    ) -> Option<Self> {
        let [l, t, r, b] = self.rect.map(f32::from);
        let [w, h] = [r - l, b - t];
        let from = [l + f32::from(self.uv[0]), t + f32::from(self.uv[1]), w, h];
        let fill = self.fill.map(|v| (f32::from(v) * opacity).round() as u16);
        let glyph = Self::stretched([l * by + x, t * by + y, w * by, h * by], from, fill, clip, node, paints)?;
        Some(Self { clip: glyph.clip | self.clip, ..glyph })
    }

    /// What to add to the clip node for an exponent of the coverage.
    pub fn power(exponent: f32) -> u32 {
        if exponent == 1.0 { 0 } else { ((exponent * 8192.0).round() as u32).clamp(1, 0x7fff) << 16 }
    }

    /// As [`Self::cut`] or [`Self::stretched`] for an instance of Rune's that is from its atlas.
    pub fn grey(i: &Instance, clip: [f32; 4], node: u32, paints: &mut Vec<[f32; 4]>) -> Option<Self> {
        let whole = |v: &f32| v.fract() == 0.0 && v.abs() < 16384.0;
        let ([u, v, w, h], power) = (i.uv, Self::power(i.params[3]));
        if w == 0.0 && i.rect.iter().all(whole) {
            return Self::cut(i.rect, [u, v], ink(i.fill), clip, node | power);
        }
        let [w, h] = if w == 0.0 { [i.rect[2], i.rect[3]] } else { [w, h] };
        let glyph = Self::stretched(i.rect, [u, v, w, h], ink(i.fill), clip, node, paints)?;
        Some(Self { clip: glyph.clip | power, ..glyph })
    }

    /// Whether it needs neither the clips nor the paints.
    pub fn is_plain(&self) -> bool {
        self.clip & (NODE | STRETCHED) == 0
    }

    /// Without what tells nothing in another paint: its clip's index, and where the paints of what it is in begin.
    pub fn apart(&self, paints: u32) -> Self {
        let mut g = Self { clip: self.clip & !NODE, ..*self };
        if g.clip & STRETCHED != 0 {
            let at = (u32::from(g.uv[0] as u16) | u32::from(g.uv[1] as u16) << 16) - paints;
            g.uv = [at as u16 as i16, (at >> 16) as u16 as i16];
        }
        g
    }

    /// The texels in `from` stretched to the box `[x, y, w, h]`.
    pub fn stretched(
        [x, y, w, h]: [f32; 4],
        from: [f32; 4],
        fill: [u16; 4],
        clip: [f32; 4],
        node: u32,
        paints: &mut Vec<[f32; 4]>,
    ) -> Option<Self> {
        let (x1, y1) = ((x + w).ceil(), (y + h).ceil());
        let whole = [x.floor(), y.floor(), x1 - x.floor(), y1 - y.floor()];
        let at = paints.len() as u32;
        let uv = [at as u16 as i16, (at >> 16) as u16 as i16];
        let glyph = Self { uv, ..Self::cut(whole, [0.0; 2], fill, clip, node | STRETCHED)? };
        paints.extend([[x, y, from[2] / w, 0.0], from]);
        Some(glyph)
    }
}

/// Bytes of the globals, and from one offset's to the next's: no GPU asks for more.
const GLOBALS: u64 = 16;
const SLOT: usize = 256;

/// A buffer that only grows.
pub(crate) struct Grow {
    pub buffer: gpu::Buffer,
    usage: gpu::BufferUsages,
}

impl Grow {
    pub fn new(g: &Gpu, usage: gpu::BufferUsages, size: u64) -> Self {
        let usage = usage | gpu::BufferUsages::COPY_DST;
        Self { buffer: Self::make(g, usage, size), usage }
    }

    fn make(g: &Gpu, usage: gpu::BufferUsages, size: u64) -> gpu::Buffer {
        g.device.create_buffer(&gpu::BufferDescriptor { label: Some("dux"), size, usage, mapped_at_creation: false })
    }

    /// Whether the buffer is a new one.
    pub fn write(&mut self, g: &Gpu, data: &[u8]) -> bool {
        let need = data.len() as u64;
        let grown = need > self.buffer.size();
        if grown {
            self.buffer = Self::make(g, self.usage, need.next_power_of_two());
        }
        if need > 0 {
            g.queue.write_buffer(&self.buffer, 0, data);
        }
        grown
    }
}

pub(crate) struct QuadPipeline {
    /// For boxes that blend, and for opaque ones.
    fills: [gpu::RenderPipeline; 2],
    /// For [`Look::Plain`].
    images: gpu::RenderPipeline,
    glyphs: gpu::RenderPipeline,
    /// For those with coverage by colour channel. Text on macOS alone has them.
    fringed: Option<gpu::RenderPipeline>,
    /// For the other quads, and for what isn't one.
    pub later: Later,
    scene_layout: gpu::BindGroupLayout,
    image_layout: gpu::BindGroupLayout,
    /// What the frames before drew with, the last one first. Windows that move at the same time take turns.
    shared: Vec<Shared>,
    /// The globals to be written.
    slots: Vec<u8>,
    things: Things,
}

/// As many windows move at once: a bar and a dock on two screens.
const SHARED: usize = 4;

/// What all draws of a frame look things up in.
struct Shared {
    globals: Steady,
    clips: Steady,
    paints: Steady,
    group: Option<gpu::BindGroup>,
    /// A frame that draws with it is held.
    held: bool,
}

impl Shared {
    fn new(g: &Gpu) -> Self {
        Self {
            globals: Steady::new(g, gpu::BufferUsages::UNIFORM, 4 * SLOT as u64),
            clips: Steady::new(g, gpu::BufferUsages::STORAGE, 4096),
            paints: Steady::new(g, gpu::BufferUsages::STORAGE, 4096),
            group: None,
            held: false,
        }
    }
}

/// What a frame draws, one kind after the other in one buffer.
struct Things {
    ring: Ring,
    starts: [u64; 4],
}

/// The kinds in [`Things`].
#[derive(Clone, Copy)]
enum Of {
    Boxes,
    Runes,
    Quads,
    Letters,
}

impl Things {
    fn write(&mut self, g: &Gpu, drawn: &Drawn) {
        let all: [&[u8]; 4] = [
            bytemuck::cast_slice(&drawn.fills),
            bytemuck::cast_slice(&drawn.instances),
            bytemuck::cast_slice(&drawn.quads),
            bytemuck::cast_slice(&drawn.glyphs),
        ];
        let mut end = 0;
        self.starts = all.map(|some| {
            end += some.len() as u64;
            end - some.len() as u64
        });
        self.ring.write(g, &all);
    }

    fn slice(&self, of: Of) -> gpu::BufferSlice<'_> {
        self.ring.now.slice(self.starts[of as usize]..)
    }
}

/// A buffer that mostly stays as it is from one frame to the next.
struct Steady {
    buffer: Grow,
    last: Vec<u8>,
}

impl Steady {
    fn new(g: &Gpu, usage: gpu::BufferUsages, size: u64) -> Self {
        Self { buffer: Grow::new(g, usage, size), last: Vec::new() }
    }

    /// Whether the buffer is a new one.
    fn write(&mut self, g: &Gpu, data: &[u8]) -> bool {
        if self.last == data {
            return false;
        }
        self.last.clear();
        self.last.extend_from_slice(data);
        self.buffer.write(g, data)
    }
}

impl QuadPipeline {
    /// `ahead` makes the pipelines that can wait on another thread.
    pub fn new(g: &Gpu, fringed: bool, ahead: bool) -> Self {
        let d = &g.device;
        let buffer = |binding, ty, min| gpu::BindGroupLayoutEntry {
            binding,
            visibility: gpu::ShaderStages::VERTEX_FRAGMENT,
            ty: gpu::BindingType::Buffer {
                ty,
                has_dynamic_offset: ty == gpu::BufferBindingType::Uniform,
                min_binding_size: NonZeroU64::new(min),
            },
            count: None,
        };
        let storage = gpu::BufferBindingType::Storage { read_only: true };
        let scene_layout = d.create_bind_group_layout(&gpu::BindGroupLayoutDescriptor {
            label: Some("dux scene"),
            entries: &[
                buffer(0, gpu::BufferBindingType::Uniform, GLOBALS),
                buffer(1, storage, size_of::<ClipNode>() as u64),
                buffer(2, storage, 16),
                texture_entry(3),
                texture_entry(4),
            ],
        });
        let image_layout = d.create_bind_group_layout(&gpu::BindGroupLayoutDescriptor {
            label: Some("dux image"),
            entries: &[texture_entry(0), sampler_entry(1), texture_entry(2)],
        });
        let layouts = [&scene_layout, &image_layout];
        let later = Later::new(g, layouts, ahead);
        let build = |module: &_, entries, stride, attributes: &[_], blend| {
            instanced(d, layouts, module, entries, stride, attributes, blend)
        };
        let over = gpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING;
        use gpu::VertexFormat::{Sint16x2, Sint16x4, Uint32, Unorm16x4};
        let packed = |of: &[(gpu::VertexFormat, u64)]| -> Vec<_> {
            let at = |(i, (format, offset)): (usize, &(_, _))| gpu::VertexAttribute {
                format: *format,
                offset: *offset,
                shader_location: i as u32,
            };
            of.iter().enumerate().map(at).collect()
        };
        let fill = module(d, "dux fill", include_str!("fill.wgsl"));
        let fills = [Some(over), None].map(|blend| {
            build(&fill, ("vs", "fs"), size_of::<Fill>(), &packed(&[(Sint16x4, 0), (Unorm16x4, 8)]), blend)
        });
        let wgsl = include_str!("quad.wgsl");
        let images = quads(d, layouts, wgsl, "fs_plain");
        let attributes = packed(&[(Sint16x4, 0), (Unorm16x4, 8), (Sint16x2, 16), (Uint32, 20)]);
        let letters = [wgsl, include_str!("glyph.wgsl")].concat();
        let grey = module(d, "dux glyphs", &letters);
        let glyphs = build(&grey, ("glyph", "grey"), size_of::<Glyph>(), &attributes, Some(over));
        let fringed = fringed.then(|| {
            let wgsl = ["enable dual_source_blending;\n", &letters, include_str!("fringe.wgsl")].concat();
            let over = gpu::BlendComponent {
                src_factor: gpu::BlendFactor::One,
                dst_factor: gpu::BlendFactor::OneMinusSrc1,
                operation: gpu::BlendOperation::Add,
            };
            let alpha = gpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING.alpha;
            let blend = Some(gpu::BlendState { color: over, alpha });
            build(&module(d, "dux fringes", &wgsl), ("glyph", "fringed"), size_of::<Glyph>(), &attributes, blend)
        });
        Self {
            fills,
            images,
            glyphs,
            fringed,
            later,
            scene_layout,
            image_layout,
            shared: Vec::new(),
            slots: Vec::new(),
            things: Things { ring: Ring::new(g), starts: [0; 4] },
        }
    }

    pub fn upload(
        &mut self,
        g: &Gpu,
        viewport: (u32, u32),
        scene: &Scene,
        [masks, glyphs]: [&gpu::TextureView; 2],
        textures_changed: bool,
    ) {
        self.slots.clear();
        for [x, y] in &scene.offsets {
            let globals = [viewport.0 as f32, viewport.1 as f32, *x, *y];
            self.slots.extend_from_slice(bytemuck::cast_slice(&globals));
            self.slots.resize(self.slots.len().next_multiple_of(SLOT), 0);
        }
        self.things.write(g, &scene.drawn);
        if textures_changed {
            self.forget_scene();
        }
        let (clips, paints) = (bytemuck::cast_slice(&scene.clips), bytemuck::cast_slice(&scene.paints));
        let has = |s: &Shared| s.globals.last == self.slots && s.clips.last == clips && s.paints.last == paints;
        if g.held.borrow().is_empty() {
            self.shared.iter_mut().for_each(|s| s.held = false);
        }
        let old = self.shared.iter().position(has).unwrap_or_else(|| {
            if self.shared.len() < SHARED {
                self.shared.push(Shared::new(g));
            } else if self.shared[SHARED - 1].held {
                g.send();
            }
            self.shared.len() - 1
        });
        self.shared[..=old].rotate_right(1);
        let shared = &mut self.shared[0];
        shared.held = true;
        let mut stale = shared.globals.write(g, &self.slots);
        stale |= shared.clips.write(g, clips);
        stale |= shared.paints.write(g, paints);
        if stale || shared.group.is_none() {
            fn entry(binding: u32, b: &Steady) -> gpu::BindGroupEntry<'_> {
                gpu::BindGroupEntry { binding, resource: b.buffer.buffer.as_entire_binding() }
            }
            shared.group = Some(g.device.create_bind_group(&gpu::BindGroupDescriptor {
                label: Some("dux scene"),
                layout: &self.scene_layout,
                entries: &[
                    gpu::BindGroupEntry {
                        binding: 0,
                        resource: gpu::BindingResource::Buffer(gpu::BufferBinding {
                            buffer: &shared.globals.buffer.buffer,
                            offset: 0,
                            size: NonZeroU64::new(GLOBALS),
                        }),
                    },
                    entry(1, &shared.clips),
                    entry(2, &shared.paints),
                    gpu::BindGroupEntry { binding: 3, resource: gpu::BindingResource::TextureView(masks) },
                    gpu::BindGroupEntry { binding: 4, resource: gpu::BindingResource::TextureView(glyphs) },
                ],
            }));
        }
    }

    /// What was uploaded last is on its way to the GPU.
    pub fn sent(&self, g: &Gpu) {
        self.things.ring.sent(g);
    }

    /// Nothing moves any more.
    pub fn rest(&self) {
        self.things.ring.rest();
    }

    /// Rune's instances, for what draws them.
    pub fn runes(&self) -> gpu::BufferSlice<'_> {
        self.things.slice(Of::Runes)
    }

    /// To call when textures it holds on to are replaced ahead of the next upload.
    pub fn forget_scene(&mut self) {
        self.shared.iter_mut().for_each(|s| s.group = None);
    }

    /// `chroma` is the second plane of a video, and any texture for others.
    pub fn image_bind(
        &self,
        g: &Gpu,
        [view, chroma]: [&gpu::TextureView; 2],
        sampler: &gpu::Sampler,
    ) -> gpu::BindGroup {
        g.device.create_bind_group(&gpu::BindGroupDescriptor {
            label: Some("dux image"),
            layout: &self.image_layout,
            entries: &[
                gpu::BindGroupEntry { binding: 0, resource: gpu::BindingResource::TextureView(view) },
                gpu::BindGroupEntry { binding: 1, resource: gpu::BindingResource::Sampler(sampler) },
                gpu::BindGroupEntry { binding: 2, resource: gpu::BindingResource::TextureView(chroma) },
            ],
        })
    }

    /// Group 0 of what draws with the frame's clips and paints.
    pub fn set_scene(&self, pass: &mut gpu::RenderPass<'_>) {
        self.set_offset(pass, 0);
    }

    fn set_offset(&self, pass: &mut gpu::RenderPass<'_>, slot: u32) {
        pass.set_bind_group(0, self.shared.first().and_then(|s| s.group.as_ref()), &[slot * SLOT as u32]);
    }

    /// `image` is the page of the atlas for glyphs that have one, and any for the rest.
    pub fn draw_parked(&self, pass: &mut gpu::RenderPass<'_>, image: &gpu::BindGroup, p: &Parked) {
        let pipeline = match p.kind {
            Kind::Fills { opaque } => &self.fills[usize::from(opaque)],
            Kind::Glyphs { page: Some(_) } => &self.glyphs,
            Kind::Glyphs { page: None } => {
                let Some(pipeline) = &self.fringed else { return };
                pipeline
            }
        };
        pass.set_pipeline(pipeline);
        self.set_offset(pass, p.slot);
        pass.set_bind_group(1, image, &[]);
        pass.set_vertex_buffer(0, p.slice());
        pass.draw(0..4, p.range.clone());
    }

    pub fn draw(
        &self,
        pass: &mut gpu::RenderPass<'_>,
        image: &gpu::BindGroup,
        look: Look,
        range: std::ops::Range<u32>,
    ) {
        let pipeline = match look {
            Look::Any => self.later.quads(),
            Look::Plain => &self.images,
            Look::Hdr => self.later.hdr(),
        };
        self.draw_with(pipeline, Of::Quads, pass, image, range);
    }

    pub fn draw_fills(
        &self,
        pass: &mut gpu::RenderPass<'_>,
        blank: &gpu::BindGroup,
        opaque: bool,
        range: std::ops::Range<u32>,
    ) {
        self.draw_with(&self.fills[usize::from(opaque)], Of::Boxes, pass, blank, range);
    }

    /// From a page of Rune's atlas.
    pub fn draw_glyphs(&self, pass: &mut gpu::RenderPass<'_>, page: &gpu::BindGroup, range: std::ops::Range<u32>) {
        self.draw_with(&self.glyphs, Of::Letters, pass, page, range);
    }

    pub fn draw_fringed(&self, pass: &mut gpu::RenderPass<'_>, blank: &gpu::BindGroup, range: std::ops::Range<u32>) {
        if let Some(pipeline) = &self.fringed {
            self.draw_with(pipeline, Of::Letters, pass, blank, range);
        }
    }

    fn draw_with(
        &self,
        pipeline: &gpu::RenderPipeline,
        of: Of,
        pass: &mut gpu::RenderPass<'_>,
        image: &gpu::BindGroup,
        range: std::ops::Range<u32>,
    ) {
        pass.set_pipeline(pipeline);
        self.set_scene(pass);
        pass.set_bind_group(1, image, &[]);
        pass.set_vertex_buffer(0, self.things.slice(of));
        pass.draw(0..4, range);
    }
}

/// A pipeline for [`Quad`]s.
fn quads(device: &gpu::Device, layouts: [&gpu::BindGroupLayout; 2], wgsl: &str, fragment: &str) -> gpu::RenderPipeline {
    let attributes: [gpu::VertexAttribute; 9] = std::array::from_fn(|i| gpu::VertexAttribute {
        format: if i == 8 { gpu::VertexFormat::Uint32x4 } else { gpu::VertexFormat::Float32x4 },
        offset: i as u64 * 16,
        shader_location: i as u32,
    });
    let module = module(device, "dux quad", wgsl);
    let over = Some(gpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
    instanced(device, layouts, &module, ("vs", fragment), size_of::<Quad>(), &attributes, over)
}

/// The one that draws any quad.
pub(super) fn any(device: &gpu::Device, [scene, image]: &[gpu::BindGroupLayout; 2]) -> gpu::RenderPipeline {
    quads(device, [scene, image], include_str!("quad.wgsl"), "fs")
}

/// The one for [`Look::Hdr`].
pub(super) fn hdr(device: &gpu::Device, [scene, image]: &[gpu::BindGroupLayout; 2]) -> gpu::RenderPipeline {
    quads(device, [scene, image], concat!(include_str!("quad.wgsl"), include_str!("hdr.wgsl")), "fs_hdr")
}

/// A pipeline that draws a box from each piece of a buffer.
fn instanced(
    device: &gpu::Device,
    layouts: [&gpu::BindGroupLayout; 2],
    module: &gpu::ShaderModule,
    (vertex, fragment): (&str, &str),
    stride: usize,
    attributes: &[gpu::VertexAttribute],
    blend: Option<gpu::BlendState>,
) -> gpu::RenderPipeline {
    let buffer =
        gpu::VertexBufferLayout { array_stride: stride as u64, step_mode: gpu::VertexStepMode::Instance, attributes };
    let strip = gpu::PrimitiveTopology::TriangleStrip;
    pipeline(device, (module, vertex), (module, fragment), &layouts, &[Some(buffer)], strip, blend)
}

pub(crate) fn module(device: &gpu::Device, label: &str, wgsl: &str) -> gpu::ShaderModule {
    device.create_shader_module(gpu::ShaderModuleDescriptor {
        label: Some(label),
        source: gpu::ShaderSource::Wgsl(wgsl.to_owned().into()),
    })
}

pub(crate) fn texture_entry(binding: u32) -> gpu::BindGroupLayoutEntry {
    gpu::BindGroupLayoutEntry {
        binding,
        visibility: gpu::ShaderStages::VERTEX_FRAGMENT,
        ty: gpu::BindingType::Texture {
            sample_type: gpu::TextureSampleType::Float { filterable: true },
            view_dimension: gpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

pub(crate) fn sampler_entry(binding: u32) -> gpu::BindGroupLayoutEntry {
    gpu::BindGroupLayoutEntry {
        binding,
        visibility: gpu::ShaderStages::VERTEX_FRAGMENT,
        ty: gpu::BindingType::Sampler(gpu::SamplerBindingType::Filtering),
        count: None,
    }
}

/// A pipeline onto [`FORMAT`]. Vertex and fragment stage are a module and its entry point each.
pub(crate) fn pipeline(
    device: &gpu::Device,
    vertex: (&gpu::ShaderModule, &str),
    fragment: (&gpu::ShaderModule, &str),
    layouts: &[&gpu::BindGroupLayout],
    buffers: &[Option<gpu::VertexBufferLayout<'_>>],
    topology: gpu::PrimitiveTopology,
    blend: Option<gpu::BlendState>,
) -> gpu::RenderPipeline {
    let layouts: Vec<_> = layouts.iter().map(|l| Some(*l)).collect();
    let layout = device.create_pipeline_layout(&gpu::PipelineLayoutDescriptor {
        label: Some("dux"),
        bind_group_layouts: &layouts,
        immediate_size: 0,
    });
    device.create_render_pipeline(&gpu::RenderPipelineDescriptor {
        label: Some("dux"),
        layout: Some(&layout),
        vertex: gpu::VertexState {
            module: vertex.0,
            entry_point: Some(vertex.1),
            compilation_options: Default::default(),
            buffers,
        },
        primitive: gpu::PrimitiveState { topology, ..Default::default() },
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(gpu::FragmentState {
            module: fragment.0,
            entry_point: Some(fragment.1),
            compilation_options: Default::default(),
            targets: &[Some(gpu::ColorTargetState { format: FORMAT, blend, write_mask: gpu::ColorWrites::ALL })],
        }),
        multiview_mask: None,
        cache: None,
    })
}
