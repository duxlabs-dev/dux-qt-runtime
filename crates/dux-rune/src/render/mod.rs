//! Draws a [`Frame`] on the GPU.

mod batch;
mod count;
mod cover;
mod damage;
mod effect;
mod flatten;
mod glyphs;
mod images;
mod later;
mod lists;
mod masks;
#[cfg(any(target_os = "linux", test))]
pub(crate) mod memory;
#[cfg(target_vendor = "apple")]
mod metal;
mod parked;
mod picture;
pub(crate) mod planes;
mod quad;
mod reach;
mod rest;
mod ring;
mod shader;
mod sheet;
mod snapshot;
#[cfg(test)]
mod tests;
mod unrolled;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use dux_scene::{Affine, Buffer, Color, Frame, Pixels};
use rune_gpu as gpu;
use rune_image::pixels::ImageAtlas;
use rune_paint::Instance;
use rune_render_core::{Renderer, WarmRenderer, offscreen::Offscreen};

use crate::gpu::{FORMAT, Gpu, PATIENCE, finish};
use crate::text::{Pages, RuneText};
pub use count::Shaded;
pub(crate) use damage::{Kept, Region};
#[cfg(feature = "native")]
pub use flatten::fragment;
pub(crate) use flatten::premultiply;
use flatten::{Flatten, Op, Scene, Target};
use glyphs::Glyphs;
pub use images::ExternalFrame;
use images::Images;
#[cfg(target_os = "linux")]
pub(crate) use images::{ClientNews, ClientPicture, ClientPixels, Like};
#[cfg(feature = "native")]
use later::Shape;
#[cfg(feature = "native")]
pub use later::native_ahead;
use masks::Masks;
use parked::Kind;
pub use picture::Picture;
use quad::QuadPipeline;
pub(crate) use quad::{Glyph, ink};
pub(crate) use shader::Ahead;
use shader::Programs;

/// The clip of a Rune instance: an upright box in device pixels, with a radius per corner from the top left on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeviceClip {
    pub rect: [f32; 4],
    pub radii: [f32; 4],
}

impl DeviceClip {
    /// Sets the clip of an instance that is otherwise complete.
    pub fn apply(&self, i: &mut Instance) {
        i.clip = self.rect;
        if self.radii != [0.0; 4] {
            i.round_clip_corners(self.radii);
        }
    }
}

/// What a frame took to draw.
#[derive(Clone, Copy, Debug, Default)]
pub struct Cost {
    /// Until the GPU has its commands.
    pub cpu: std::time::Duration,
    /// From then until it has carried them out.
    pub gpu: std::time::Duration,
    pub passes: usize,
    /// Draws with the same pipeline, textures and clip. Rune may split one of its own by the kinds in it.
    pub batches: usize,
    /// Boxes, glyphs and pictures, and how many of them were taken over from an earlier frame.
    pub drawn: usize,
    pub kept: usize,
    pub shaded: Shaded,
}

/// Pipelines, and what they keep on the GPU between frames.
pub(crate) struct Parts {
    quads: QuadPipeline,
    images: Images,
    masks: Masks,
    glyphs: Glyphs,
    shaders: shader::Shaders,
    lists: lists::Lists,
}

pub(crate) struct Painter {
    pub gpu: Rc<Gpu>,
    renderer: Renderer,
    parts: Parts,
    scene: Scene,
    pub(crate) text: Rc<RuneText>,
    /// The colour glyphs in use.
    emoji: Rc<RefCell<ImageAtlas>>,
    /// Whether one was asked for since the last paint.
    emoji_asked: Rc<Cell<bool>>,
    /// The target of [`Painter::measure`].
    measured: Option<((u32, u32), Offscreen)>,
    grabs: Vec<Arc<snapshot::Grab>>,
    /// Tells on stderr what each paint shades.
    counts: bool,
    /// Goes up when glyphs come out another way than before.
    looks: u64,
    /// The size and the glyphs that Rune's renderer has, and whether it needs nothing more for them.
    taken: Option<((u32, u32), Pages)>,
    settled: bool,
    /// Of every target so far. One for all lets them share the upload of the globals.
    viewport: (u32, u32),
}

#[cfg(target_os = "linux")]
impl Drop for Painter {
    fn drop(&mut self) {
        self.parts.images.end_importer(&self.gpu);
    }
}

/// What takes long to make and any thread can.
pub(crate) struct Warm {
    gpu: Gpu,
    renderer: WarmRenderer,
    quads: QuadPipeline,
}

impl Warm {
    /// `ahead` makes what the first frame can do without on another thread.
    pub fn new(ahead: bool) -> Result<Self, String> {
        Self::on(Gpu::new()?, ahead)
    }

    pub fn on(gpu: Gpu, ahead: bool) -> Result<Self, String> {
        #[cfg(target_vendor = "apple")]
        metal::register();
        let quads = QuadPipeline::new(&gpu, cfg!(target_os = "macos"), ahead);
        Ok(Self { renderer: later::renderer(&gpu, &quads.later)?, quads, gpu })
    }
}

impl Painter {
    pub fn new(warm: Warm, text: Rc<RuneText>) -> Self {
        let Warm { gpu, renderer, quads } = warm;
        let mut renderer = Renderer::from_warm(renderer);
        // Colours blend as they are encoded, as in Qt Quick.
        renderer.set_srgb_blend(true);
        // Nor does that add grain to gradients and shadows. Next to ours, Rune's would look different.
        renderer.set_dither(false);
        // It would take the instances of all passes for those of one, and what is in a texture for hidden in the window.
        renderer.set_occlusion_disabled(true);
        let images = Images::new(&gpu, &quads);
        let masks = Masks::new(&gpu);
        let glyphs = Glyphs::new(&gpu);
        let parts =
            Parts { quads, images, masks, glyphs, shaders: shader::Shaders::new(&gpu), lists: Default::default() };
        rune_core::render_used::mark_image_upload();
        text.with_atlas(&mut |atlas| renderer.attach_text(atlas));
        #[cfg(not(feature = "native"))]
        let emoji = Rc::new(RefCell::new(ImageAtlas::default()));
        #[cfg(feature = "native")]
        let emoji = text.images().clone();
        let atlas = emoji.clone();
        let emoji_asked = Rc::new(Cell::new(false));
        let asked = emoji_asked.clone();
        text.set_image_placer(Box::new(move |pixels, size| {
            asked.set(true);
            atlas.borrow_mut().place(pixels, size)
        }));
        let counts = std::env::var_os("DUX_COUNT_FRAMES").is_some();
        Self {
            renderer,
            parts,
            scene: Scene::default(),
            text,
            emoji,
            emoji_asked,
            measured: None,
            grabs: Vec::new(),
            counts,
            looks: 0,
            taken: None,
            settled: false,
            viewport: (1, 1),
            gpu: Rc::new(gpu),
        }
    }

    pub fn set_external(&mut self, id: u64, frame: Option<ExternalFrame>) -> Result<(), String> {
        self.parts.images.set_external(&self.gpu, id, frame)
    }

    /// What another process drew, with its number, in place of what it drew before.
    #[cfg(target_os = "linux")]
    pub(crate) fn set_client(&mut self, id: u64, picture: Option<(u64, ClientPicture)>) -> Result<(), String> {
        self.parts.images.set_client(&self.gpu, id, picture)
    }

    /// Lets go of what of other processes isn't `seen` and has a picture waiting in its place. Not within a paint.
    #[cfg(target_os = "linux")]
    pub(crate) fn forget_unseen(&mut self, seen: impl Fn(u64) -> bool) {
        self.parts.images.forget_unseen(&self.gpu, seen);
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn drop_client(&mut self, id: u64) {
        self.parts.images.drop_client(&self.gpu, id);
    }

    /// Whether the next submission hands shared memory over to the GPU and back.
    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn hands_over(&self) -> bool {
        self.parts.images.hands_over()
    }

    /// Of memory that other processes shared and that its owner let go of, nothing stays. Not within a paint.
    #[cfg(target_os = "linux")]
    pub(crate) fn forget_gone(&mut self) {
        self.parts.images.forget_gone(&self.gpu);
    }

    /// What the paints since the last call did with such pictures.
    #[cfg(target_os = "linux")]
    pub(crate) fn client_news(&mut self) -> Vec<ClientNews> {
        self.parts.images.client_news()
    }

    #[cfg(any(target_os = "linux", test))]
    pub(crate) fn set_planes(&mut self, id: u64, textures: [&gpu::Texture; 2], planes: planes::Planes) {
        self.parts.images.set_planes(id, textures, planes);
    }

    /// The external textures the last paint asked for, there or not.
    pub fn external_used(&self) -> &std::collections::BTreeSet<u64> {
        &self.parts.images.external_used
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn has_pictures_to_lose(&self) -> bool {
        self.parts.images.has_pictures_to_lose()
    }

    /// Those of other processes of which the last paint leaves something to see.
    #[cfg(target_os = "linux")]
    pub(crate) fn external_shown(&self) -> &[u64] {
        &self.parts.images.shown
    }

    /// Draws `frame` into `view` and submits it. `then` records what comes after. Gives what could not be drawn.
    pub fn paint(
        &mut self,
        frame: &Frame,
        scale: f64,
        view: &gpu::TextureView,
        size: (u32, u32),
        then: impl FnOnce(&mut gpu::CommandEncoder),
    ) -> Vec<String> {
        self.prepare(frame, scale, size);
        self.draw(Some((view, &Region::whole(size))), then)
    }

    /// Works out what to draw for `frame` into a target of `size`.
    pub fn prepare(&mut self, frame: &Frame, scale: f64, size: (u32, u32)) {
        let g = &*self.gpu.clone();
        if self.parts.quads.later.done() {
            // What another shader had to draw.
            self.parts.lists.clear();
        }
        self.parts.images.tick(scale);
        self.parts.shaders.tick();
        self.parts.masks.tick();
        self.text.fringes().tick();
        if self.text.take_relit() | self.text.clear_out() {
            self.parts.lists.clear();
            self.looks += 1;
        }
        self.text.begin_frame(self.parts.lists.tick());
        for attempt in 0.. {
            self.scene.reset();
            self.parts.shaders.reset();
            self.parts.images.begin();
            let mut f = Flatten::new(g, &mut self.scene, &mut self.parts, &self.text, scale, self.looks);
            f.frame(&frame.list, Affine::scale(scale, scale), size, frame.clear);
            let (masks, glyphs) = (self.parts.masks.full, self.text.fringes().full);
            if !masks && !glyphs {
                break;
            }
            // What makes room is written over.
            g.send();
            // Textures begun in the lost attempt are marked fresh without having been drawn.
            self.parts.images.spoil();
            if (masks && !self.parts.masks.make_room(g, attempt))
                || (glyphs && !self.text.fringes().make_room(g.max_texture(), attempt))
            {
                self.scene.problems.insert("the frame's paths and text don't fit on this GPU".into());
                break;
            }
        }
        self.parts.masks.draw(g);
    }

    /// Tells `kept` what was prepared.
    pub fn compare(&mut self, kept: &mut Kept, size: (u32, u32), clear: Color) {
        kept.update(&mut self.scene.marks, size, clear);
    }

    /// Draws what was prepared and submits it, the frame itself only into the given part of `into`. What it needs of
    /// textures is drawn either way.
    pub fn draw(
        &mut self,
        into: Option<(&gpu::TextureView, &Region)>,
        then: impl FnOnce(&mut gpu::CommandEncoder),
    ) -> Vec<String> {
        let problems = self.draw_held(into, then);
        self.send();
        problems
    }

    /// Submits the windows drawn since.
    pub fn send(&mut self) {
        self.gpu.send();
        self.parts.quads.sent(&self.gpu);
    }

    /// As [`Self::draw`], to be submitted with the next windows by [`Self::send`].
    pub fn draw_held(
        &mut self,
        into: Option<(&gpu::TextureView, &Region)>,
        then: impl FnOnce(&mut gpu::CommandEncoder),
    ) -> Vec<String> {
        self.submit(into, then);
        self.scene.settle();
        self.scene.problems.iter().cloned().collect()
    }

    fn submit(&mut self, into: Option<(&gpu::TextureView, &Region)>, then: impl FnOnce(&mut gpu::CommandEncoder)) {
        let g = &*self.gpu.clone();
        if let Some((_, region)) = into {
            self.scene.close_frame(region);
        } else if !self.scene.passes.iter().any(|p| matches!(p.target, Target::Texture(_)))
            && !self.parts.images.owes(g)
        {
            // The same picture again. What the next one needs besides is uploaded with that.
            return;
        }
        let view = into.map(|i| i.0);
        let larger = |v: (u32, u32), p: &flatten::Pass| (v.0.max(p.size.0), v.1.max(p.size.1));
        self.viewport = self.scene.passes.iter().fold(self.viewport, larger);
        let viewport = self.viewport;
        let scene = &self.scene;
        let parts = &mut self.parts;
        parts.glyphs.upload(g, &mut self.text.fringes());
        let changed = parts.masks.sheet.take_fresh() | parts.glyphs.sheet.take_fresh();
        parts.quads.upload(g, viewport, scene, [&parts.masks.sheet.view, &parts.glyphs.sheet.view], changed);
        parts.shaders.upload(g);
        let renderer = &mut self.renderer;
        #[cfg(feature = "native")]
        let overlay = self.text.hold_images();
        #[cfg(not(feature = "native"))]
        let overlay = false;
        let emoji = &mut *self.emoji.borrow_mut();
        // Most frames have none, and never had.
        let asked = cfg!(feature = "native") || self.emoji_asked.replace(false);
        let mut uploads = asked || !(emoji.pages.is_empty() && renderer.images.is_empty());
        if uploads {
            if asked {
                g.send();
            }
            renderer.upload_images(&g.device, &g.queue, emoji);
            if overlay {
                emoji.end_overlay_frame();
            } else {
                emoji.end_frame();
            }
        }
        // For the glyphs and the size alone. The instances go with the other things: Rune would submit them by themselves.
        let instances: &[Instance] = &[];
        // Except for a fragment, which is drawn by the batches Rune makes of them.
        #[cfg(feature = "native")]
        let is_fragment = |op: &Op| matches!(op, Op::Rune { shape: Shape::Native, .. });
        #[cfg(feature = "native")]
        let instances = if scene.passes.iter().any(|p| p.draws().any(|(_, op)| is_fragment(op))) {
            &scene.drawn.instances
        } else {
            instances
        };
        let now = self.text.pages().map(|p| (viewport, p));
        if now.is_none() || self.taken != now || !self.settled || !instances.is_empty() {
            uploads = true;
            g.send();
            self.text.with_atlas(&mut |atlas| {
                renderer.prepare(&g.device, &g.queue, atlas, instances, viewport);
            });
            // Once more after the first time: Rune clears up behind itself.
            self.settled = now.is_some() && self.taken == now;
            self.taken = self.text.pages().map(|p| (viewport, p));
        }
        let pages = std::iter::once(&renderer.atlas).chain(renderer.atlas_pages.iter().map(|p| &p.0));
        parts.glyphs.see(pages.map(|p| &**p), |view| parts.images.bind_view(g, &parts.quads, view));

        let mut encoder = g.device.create_command_encoder(&Default::default());
        if uploads {
            // Or they would be a submission of their own.
            renderer.flush_uploads(&mut encoder);
        }
        for p in &scene.passes {
            let Some(view) = (match &p.target {
                Target::Frame => view,
                Target::Texture(v) => Some(v),
            }) else {
                continue;
            };
            let c = p.clear.map(f64::from);
            let mut pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
                label: Some("dux"),
                color_attachments: &[Some(gpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: gpu::Operations {
                        load: match p.part {
                            None => gpu::LoadOp::Clear(gpu::Color { r: c[0], g: c[1], b: c[2], a: c[3] }),
                            Some(_) => gpu::LoadOp::Load,
                        },
                        store: gpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_viewport(0.0, 0.0, viewport.0 as f32, viewport.1 as f32, 0.0, 1.0);
            for (cut, op) in p.draws() {
                if let Some([x, y, w, h]) = cut {
                    pass.set_scissor_rect(x, y, w, h);
                }
                match op {
                    Op::Rune { range, shape, .. } => {
                        let Some(pipeline) = parts.quads.later.shape(*shape) else { continue };
                        pass.set_pipeline(pipeline);
                        pass.set_vertex_buffer(0, parts.quads.runes());
                        #[cfg(feature = "native")]
                        if *shape == Shape::Native {
                            flatten::draw_fragment(renderer, &mut pass, range.clone());
                            continue;
                        }
                        let mut from = range.start;
                        let all = &scene.drawn.instances[range.start as usize..range.end as usize];
                        for run in all.chunk_by(|a, b| shape.page(a) == shape.page(b)) {
                            let to = from + run.len() as u32;
                            let page = shape.page(&run[0]);
                            let group = match shape {
                                later::Shape::Glyph if page > 0 => renderer.atlas_pages.get(page - 1).map(|p| &p.1),
                                _ => renderer.images.get(page).and_then(Option::as_ref).map(|p| &p.1),
                            };
                            pass.set_bind_group(0, group.unwrap_or(&renderer.bind_group), &[]);
                            pass.draw(0..shape.vertices(), from..to);
                            from = to;
                        }
                    }
                    Op::Fills { range, opaque } => {
                        parts.quads.draw_fills(&mut pass, &parts.images.blank, *opaque, range.clone());
                    }
                    Op::Quads { range, bind, look } => {
                        let image = bind.as_ref().map_or(&parts.images.blank, |b| &b.group);
                        parts.quads.draw(&mut pass, image, *look, range.clone());
                    }
                    Op::Glyphs { range, page: None } => {
                        parts.quads.draw_fringed(&mut pass, &parts.images.blank, range.clone());
                    }
                    Op::Glyphs { range, page: Some(page) } => {
                        if let Some(page) = parts.glyphs.page(*page) {
                            parts.quads.draw_glyphs(&mut pass, page, range.clone());
                        }
                    }
                    Op::Shader { op, .. } => {
                        // Its matrix is for the whole target.
                        pass.set_viewport(0.0, 0.0, p.size.0 as f32, p.size.1 as f32, 0.0, 1.0);
                        parts.shaders.draw(&mut pass, op);
                        pass.set_viewport(0.0, 0.0, viewport.0 as f32, viewport.1 as f32, 0.0, 1.0);
                    }
                    Op::Effect { at, group, .. } | Op::Down { at, group } => {
                        let effects = parts.quads.later.effects();
                        effects.draw(&mut pass, &parts.quads, matches!(op, Op::Down { .. }), group, *at);
                    }
                    Op::Parked(p) => {
                        let page = match p.kind {
                            Kind::Glyphs { page: Some(page) } => parts.glyphs.page(page),
                            _ => Some(&parts.images.blank),
                        };
                        if let Some(page) = page {
                            parts.quads.draw_parked(&mut pass, page, p);
                        }
                    }
                    // Opened when the pass was closed.
                    Op::Kept(_) => {}
                    // Taken out once it was clear what covers it.
                    Op::Shows(_) => {}
                }
            }
        }
        if self.counts {
            let sizes = scene.passes.iter().map(|p| {
                let of = |r: &Region| format!("/{}", r.boxes().iter().map(|b| batch::size(*b)).sum::<f32>());
                format!("{}x{}{}", p.size.0, p.size.1, p.part.as_ref().map(of).unwrap_or_default())
            });
            let sizes = sizes.collect::<Vec<_>>();
            eprintln!("dux-frame passes={} {}", sizes.join(","), Shaded::of(scene));
        }
        then(&mut encoder);
        if uploads {
            self.renderer.before_submit(&mut encoder);
        }
        self.parts.images.submit(g, encoder);
    }

    /// Whether the frame painted last looks different when it is painted again: text whose scale changed is only
    /// drawn as it should once the scale stays. Or some of it wasn't drawn yet.
    pub fn restless(&self) -> bool {
        self.text.restless() || self.scene.lacks
    }

    /// Makes nothing ahead any more, and has the threads that wait for the GPU end.
    pub fn cool_down(&mut self) {
        #[cfg(target_os = "linux")]
        self.parts.images.end_importer(&self.gpu);
        self.parts.quads.later.stop();
        self.parts.shaders.programs.stop();
    }

    /// To make programs for it ahead.
    pub fn programs(&self) -> Arc<Programs> {
        self.parts.shaders.programs.clone()
    }

    pub fn measure(&mut self, frame: &Frame, scale: f64) -> Result<Cost, String> {
        let size = ((frame.size.w * scale) as u32, (frame.size.h * scale) as u32);
        let target = match self.measured.take() {
            Some((of, t)) if of == size => t,
            _ => Offscreen::with_format(&self.gpu.device, size.0, size.1, FORMAT),
        };
        let patient = std::mem::replace(&mut self.parts.quads.later.patient, true);
        let start = std::time::Instant::now();
        self.prepare(frame, scale, size);
        self.submit(Some((&target.view, &Region::whole(size))), |_| {});
        self.send();
        // Of the buffers that a frame which comes late gives back.
        let shaded = Shaded::of(&self.scene);
        self.scene.settle();
        let problems: Vec<_> = self.scene.problems.iter().cloned().collect();
        let cpu = start.elapsed();
        self.parts.quads.later.patient = patient;
        finish(&self.gpu.device, PATIENCE)?;
        self.measured = Some((size, target));
        let s = &self.scene;
        let cost = Cost {
            cpu,
            gpu: start.elapsed() - cpu,
            passes: s.passes.len(),
            batches: s.passes.iter().map(|p| p.ops.len()).sum(),
            drawn: s.count,
            kept: s.kept,
            shaded,
        };
        if problems.is_empty() { Ok(cost) } else { Err(problems.join("; ")) }
    }

    /// Draws without a window and reads the pixels back.
    pub fn render(&mut self, frame: &Frame, scale: f64) -> Result<Pixels, String> {
        self.picture(frame, scale, true)
    }

    /// As [`Painter::render`], or without `settle` as a window shows the frame at first.
    pub(crate) fn picture(&mut self, frame: &Frame, scale: f64, settle: bool) -> Result<Pixels, String> {
        let (width, height) = self.picture_size(frame, scale)?;
        let target = Offscreen::with_format(&self.gpu.device, width, height, FORMAT);
        self.draw_picture(frame, scale, settle, &target.view, (width, height), |e| target.copy(e))?;
        // Rune's own wait has no end.
        finish(&self.gpu.device, PATIENCE)?;
        Ok(Self::pixels(&target.read(&self.gpu.device), (width, height)))
    }

    fn pixels(bytes: &[u8], (width, height): (u32, u32)) -> Pixels {
        let mut rgba = Buffer::copy_of(bytes);
        for px in rgba.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
        }
        Pixels { width, height, rgba }
    }

    fn picture_size(&self, frame: &Frame, scale: f64) -> Result<(u32, u32), String> {
        // Whole pixels divided by the scale can come back a hair over.
        let px = |v: f64| (v * scale - 1e-6).ceil().max(1.0) as u32;
        let (width, height) = (px(frame.size.w), px(frame.size.h));
        let max = self.gpu.max_texture();
        if width > max || height > max {
            return Err(format!("a frame of {width}x{height} is over this GPU's {max} pixels"));
        }
        Ok((width, height))
    }

    fn draw_picture(
        &mut self,
        frame: &Frame,
        scale: f64,
        settle: bool,
        view: &gpu::TextureView,
        size: (u32, u32),
        mut copy: impl FnMut(&mut gpu::CommandEncoder),
    ) -> Result<(), String> {
        let patient = std::mem::replace(&mut self.parts.quads.later.patient, settle);
        let mut problems = self.paint(frame, scale, view, size, &mut copy);
        if settle && self.restless() {
            problems = self.paint(frame, scale, view, size, &mut copy);
        }
        self.parts.quads.later.patient = patient;
        if !problems.is_empty() {
            return Err(problems.join("; "));
        }
        Ok(())
    }
}
