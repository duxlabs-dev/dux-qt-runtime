//! The pipelines a first frame can do without. A driver that hasn't seen their shaders takes up to 80 ms for one, so
//! threads make them while the first frames are drawn, the likeliest first. What needs one before that is drawn another
//! way, or in a later frame.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle};

use rune_core::Blend;
use rune_gpu as gpu;
use rune_paint::{Instance, KIND_GLYPH, KIND_RECT, KIND_SEGMENT, KIND_SHADOW, KIND_TRIANGLE};
use rune_render_core::pipelines::cache::{self, CachedUber, DevicePipelineGuard, UberKey, UberPipelineKey};
use rune_render_core::pipelines::choose_pipeline_cache;
use rune_render_core::variant::{Source, Uber, rect_fast_wgsl};
use rune_render_core::{Renderer, WarmRenderer, blend_state, dxbc::Shaders, metallib};

use super::effect::EffectPipelines;
use super::quad;
use crate::gpu::{FORMAT, Gpu};

/// Which of Rune's shaders draws an instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shape {
    /// A box that no rounded clip touches.
    Plain,
    /// Any other box, one that a soft clip touches too.
    Clipped,
    Shadow,
    /// Colour glyphs too.
    Image,
    /// Lines and triangles, which only native views have.
    Stroke,
    /// Those of a native view that fade at an edge.
    Glyph,
    /// What else only native views have. The shader for it draws everything: some drivers take 300 ms for it.
    #[cfg(feature = "native")]
    Native,
}

impl Shape {
    /// Corners of the strip its vertex shader makes of an instance. Rune's box has its filled middle apart from the rim,
    /// `FAST_SHAPE_VERTICES` in its renderer.
    pub fn vertices(self) -> u32 {
        if self == Self::Plain { 14 } else { 4 }
    }

    /// The page of the glyphs or of the pictures that an instance is from.
    pub fn page(self, i: &Instance) -> usize {
        match self {
            Self::Image => i.params[0] as usize,
            Self::Glyph => i.params[2] as usize,
            _ => 0,
        }
    }

    pub fn of(i: &Instance) -> Self {
        match i.params[1] {
            KIND_RECT if i.fade == [0; 4] => Self::Plain,
            KIND_RECT => Self::Clipped,
            KIND_SHADOW => Self::Shadow,
            KIND_SEGMENT | KIND_TRIANGLE => Self::Stroke,
            KIND_GLYPH => Self::Glyph,
            _ => Self::Image,
        }
    }
}

#[cfg(feature = "native")]
static NATIVE_AHEAD: AtomicBool = AtomicBool::new(false);

/// Make the small shaders that only native views may need with the others, before one is shown.
#[cfg(feature = "native")]
pub fn native_ahead() {
    NATIVE_AHEAD.store(true, Ordering::Relaxed);
}

struct All {
    device: gpu::Device,
    /// Of Rune's pipelines.
    layout: gpu::PipelineLayout,
    bind: gpu::BindGroupLayout,
    /// `shape.wgsl`, which most of them are of.
    module: OnceLock<gpu::ShaderModule>,
    /// By [`Shape`].
    shapes: [OnceLock<gpu::RenderPipeline>; 6 + cfg!(feature = "native") as usize],
    quads: OnceLock<gpu::RenderPipeline>,
    hdr: OnceLock<gpu::RenderPipeline>,
    quad_layouts: [gpu::BindGroupLayout; 2],
    effects: OnceLock<EffectPipelines>,
    stop: AtomicBool,
}

impl All {
    fn quads(&self) -> &gpu::RenderPipeline {
        self.quads.get_or_init(|| quad::any(&self.device, &self.quad_layouts))
    }

    fn effects(&self) -> &EffectPipelines {
        self.effects.get_or_init(|| EffectPipelines::new(&self.device, &self.quad_layouts[0]))
    }

    fn shape(&self, shape: Shape) -> &gpu::RenderPipeline {
        self.shapes[shape as usize].get_or_init(|| {
            let d = &self.device;
            let shader = match shape {
                #[cfg(feature = "native")]
                Shape::Native => Shaders::from_wgsl(d, Some("dux native"), metallib::uber_wgsl()),
                Shape::Plain => Shaders::from_flat_wgsl(d, Some("dux box"), rect_fast_wgsl()),
                Shape::Clipped | Shape::Shadow | Shape::Image | Shape::Stroke | Shape::Glyph => {
                    let module = self.module.get_or_init(|| quad::module(d, "dux shape", include_str!("shape.wgsl")));
                    let fragment = match shape {
                        Shape::Shadow => "shadow",
                        Shape::Image => "picture",
                        Shape::Stroke => "stroke",
                        Shape::Glyph => "glyph",
                        _ => "clipped",
                    };
                    let buffers = &[Some(metallib::uber_vertex_layout())];
                    let strip = gpu::PrimitiveTopology::TriangleStrip;
                    let blend = Some(blend_state(Blend::SourceOver));
                    return quad::pipeline(d, (module, "vs"), (module, fragment), &[&self.bind], buffers, strip, blend);
                }
            };
            let blend = blend_state(Blend::SourceOver);
            Renderer::pipeline_with(d, &self.layout, &shader, FORMAT, "vs", "dux shape", blend)
        })
    }

    #[cfg(feature = "native")]
    fn native_ahead(&self) {
        if NATIVE_AHEAD.load(Ordering::Relaxed) {
            self.shape(Shape::Glyph);
            self.shape(Shape::Stroke);
        }
    }

    /// What each thread makes. The first frame waits for the first.
    const THREADS: [&[fn(&Self)]; 2] = [
        &[|a| _ = a.shape(Shape::Plain), |a| _ = a.effects(), |a| _ = a.shape(Shape::Image)],
        &[
            |a| _ = a.quads(),
            |a| _ = a.shape(Shape::Shadow),
            |a| _ = a.shape(Shape::Clipped),
            #[cfg(feature = "native")]
            |a| a.native_ahead(),
        ],
    ];

    #[cfg(feature = "native")]
    const NATIVE: &[fn(&Self)] = &[|a| _ = a.shape(Shape::Native)];

    fn make(self: Arc<Self>, all: &[fn(&Self)]) {
        all.iter().take_while(|_| !self.stop.load(Ordering::Relaxed)).for_each(|make| make(&self));
    }
}

pub(crate) struct Later {
    all: Arc<All>,
    threads: Vec<JoinHandle<()>>,
    /// The thread for [`Shape::Native`], from when that is first asked for.
    #[cfg(feature = "native")]
    native: std::cell::OnceCell<Option<JoinHandle<()>>>,
    #[cfg(feature = "native")]
    ahead: bool,
    /// Every pipeline is waited for, for the same pixels each time.
    pub patient: bool,
    /// As if no thread ever came to one of Rune's.
    #[cfg(test)]
    pub stalled: bool,
}

fn spawn(all: &Arc<All>, steps: &'static [fn(&All)]) -> Option<JoinHandle<()>> {
    let all = all.clone();
    thread::Builder::new().name("warm-up".into()).spawn(move || all.make(steps)).ok()
}

impl Drop for Later {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Later {
    /// Begins to make them. Without `ahead` each is made when it is asked for.
    pub fn new(g: &Gpu, quad_layouts: [&gpu::BindGroupLayout; 2], ahead: bool) -> Self {
        let device = &g.device;
        let bind = device.create_bind_group_layout(&gpu::BindGroupLayoutDescriptor {
            label: Some("dux shapes"),
            entries: &metallib::uber_bind_entries(),
        });
        let layout = device.create_pipeline_layout(&metallib::uber_pipeline_layout(&[Some(&bind)]));
        let all = Arc::new(All {
            device: device.clone(),
            layout,
            bind,
            module: OnceLock::new(),
            shapes: Default::default(),
            quads: OnceLock::new(),
            hdr: OnceLock::new(),
            quad_layouts: quad_layouts.map(Clone::clone),
            effects: OnceLock::new(),
            stop: AtomicBool::new(false),
        });
        let threads = All::THREADS.into_iter().filter(|_| ahead).filter_map(|steps| spawn(&all, steps)).collect();
        Self {
            all,
            threads,
            #[cfg(feature = "native")]
            native: Default::default(),
            #[cfg(feature = "native")]
            ahead,
            patient: false,
            #[cfg(test)]
            stalled: false,
        }
    }

    /// Ends the threads after what they are making now. The process must not end within that.
    pub fn stop(&mut self) {
        self.all.stop.store(true, Ordering::Relaxed);
        self.join();
    }

    fn join(&mut self) {
        for t in self.threads.drain(..) {
            _ = t.join();
        }
        #[cfg(feature = "native")]
        if let Some(t) = self.native.take().flatten() {
            _ = t.join();
        }
    }

    /// Whether the last of them has been made since this was last asked.
    pub fn done(&mut self) -> bool {
        let done = !self.threads.is_empty() && self.threads.iter().all(JoinHandle::is_finished);
        if done {
            self.join();
        }
        done
    }

    /// What draws every quad.
    pub fn quads(&self) -> &gpu::RenderPipeline {
        self.all.quads()
    }

    /// What draws videos in HDR. Few programs ever have one, so nothing makes it ahead.
    pub fn hdr(&self) -> &gpu::RenderPipeline {
        self.all.hdr.get_or_init(|| quad::hdr(&self.all.device, &self.all.quad_layouts))
    }

    pub fn effects(&self) -> &EffectPipelines {
        self.all.effects()
    }

    /// `None` while another thread is to make it.
    pub fn shape(&self, shape: Shape) -> Option<&gpu::RenderPipeline> {
        #[cfg(test)]
        if self.stalled && !self.patient && shape != Shape::Plain {
            return None;
        }
        #[cfg(feature = "native")]
        if shape == Shape::Native && !self.patient && self.ahead {
            self.native.get_or_init(|| spawn(&self.all, All::NATIVE));
            return self.all.shapes[shape as usize].get();
        }
        let waits = self.patient || self.threads.is_empty() || shape == Shape::Plain;
        if waits { Some(self.all.shape(shape)) } else { self.all.shapes[shape as usize].get() }
    }
}

/// Rune's renderer without the shader for everything, which it would make at once. It draws nothing by itself: it has
/// the instances, the pages of glyphs and the pictures.
pub(crate) fn renderer(g: &Gpu, later: &Later) -> Result<WarmRenderer, String> {
    // The driver has a cache of its own.
    choose_pipeline_cache(false);
    let guard = DevicePipelineGuard::register(&g.adapter, &g.device);
    let uber = UberKey::Classic { precompiled: cache::classic_precompiled() };
    if let Some(known) = cache::for_device(&g.device) {
        let (bind_layout, layout) = (later.all.bind.clone(), later.all.layout.clone());
        known.put_uber(uber, CachedUber { bind_layout, layout, shader: None, source: Source::Compiled });
        let key = UberPipelineKey { uber, format: FORMAT, vertex_entry: "vs", blend: Blend::SourceOver };
        known.put_uber_pipeline(key, later.all.shape(Shape::Plain).clone());
    }
    // Never the shader that also draws glyphs from their outlines.
    #[cfg(target_os = "macos")]
    let mut renderer = Renderer::try_new_warm(&g.device, FORMAT)?;
    #[cfg(not(target_os = "macos"))]
    let mut renderer = Renderer::try_create(&g.device, FORMAT, true)?.into_warm().ok_or("Rune kept its renderer")?;
    drop(guard);
    // It is not to make shaders for text by itself. The masks of glyphs are filled here.
    renderer.uber = Uber::Unavailable;
    renderer.cpu_atlas_fills = true;
    renderer.pinned = Some(Vec::new());
    Ok(renderer)
}
