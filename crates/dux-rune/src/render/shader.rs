//! `ShaderCmd`: programs that come with the QML, as pipelines of their own.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, RwLock};

use dux_scene::{Affine, Rect, ShaderCmd, ShaderMaker, ShaderProgram};
use rune_core::task::block_on;
use rune_gpu as gpu;

use super::damage::{hash, mix};
use super::flatten::{Flatten, Op};
use super::images::View;
use super::quad::{self, IMAGE, Quad};
use crate::gpu::Gpu;

/// Positions come in clip space already.
const DEFAULT_VERTEX: &str = "
struct Out { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> }
@vertex fn main(@location(0) pos: vec4<f32>, @location(1) uv: vec2<f32>) -> Out { return Out(pos, uv); }
";

/// Uniform blocks share buffers of this size. Larger blocks get one to themselves.
const PAGE: usize = 64 * 1024;
const ALIGN: usize = 256;

pub(crate) struct Program {
    /// Without and with blending.
    pipelines: [OnceLock<gpu::RenderPipeline>; 2],
    modules: (gpu::ShaderModule, gpu::ShaderModule),
    layout: gpu::BindGroupLayout,
}

type Made = Arc<OnceLock<Result<Program, String>>>;

/// The programs of a GPU, which any thread can make.
pub(crate) struct Programs {
    device: gpu::Device,
    all: Mutex<HashMap<u64, Made>>,
    /// Whether none are to be made ahead any more. Locked for reading while one is.
    over: RwLock<bool>,
}

impl Programs {
    pub fn new(g: &Gpu) -> Self {
        Self { device: g.device.clone(), all: Mutex::default(), over: RwLock::default() }
    }

    fn get(&self, p: &ShaderProgram) -> Made {
        let made = self.all.lock().unwrap_or_else(PoisonError::into_inner).entry(p.hash).or_default().clone();
        made.get_or_init(|| compile(&self.device, p));
        made
    }

    /// Makes none ahead from now on, and waits for those begun. The process must not end within that.
    pub fn stop(&self) {
        *self.over.write().unwrap_or_else(PoisonError::into_inner) = true;
    }
}

/// Makes programs before a frame needs them, once there is a GPU.
#[derive(Default)]
pub(crate) struct Ahead(Mutex<Option<Arc<Programs>>>);

impl Ahead {
    pub fn set(&self, programs: Arc<Programs>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(programs);
    }

    #[cfg(target_os = "linux")]
    pub fn clear(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

impl ShaderMaker for Ahead {
    fn make(&self, program: &ShaderProgram) {
        let programs = self.0.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some(programs) = programs {
            let over = programs.over.read().unwrap_or_else(PoisonError::into_inner);
            if !*over {
                programs.get(program);
            }
        }
    }
}

struct Page {
    buffer: gpu::Buffer,
    data: Vec<u8>,
    size: usize,
}

/// The program, the page of its uniforms and its textures.
type GroupKey = (u64, usize, Vec<(u64, usize)>);

pub(crate) struct Shaders {
    pub programs: Arc<Programs>,
    pages: Vec<Page>,
    groups: HashMap<GroupKey, (gpu::BindGroup, u64)>,
    /// Position and texture coordinates.
    vertices: Vec<[f32; 6]>,
    vertex_buffer: Option<quad::Grow>,
    clock: u64,
}

impl Shaders {
    pub fn new(g: &Gpu) -> Self {
        Self {
            programs: Arc::new(Programs::new(g)),
            pages: Vec::new(),
            groups: HashMap::new(),
            vertices: Vec::new(),
            vertex_buffer: None,
            clock: 0,
        }
    }

    pub fn reset(&mut self) {
        self.pages.iter_mut().for_each(|p| p.data.clear());
        self.vertices.clear();
    }

    /// Once a paint.
    pub fn tick(&mut self) {
        self.clock += 1;
        let clock = self.clock;
        // They keep their textures, and cost little to make again.
        self.groups.retain(|_, g| g.1 + 8 > clock);
    }

    /// Forgets its binds, which keep the textures of other windows.
    pub fn rest(&mut self) {
        self.groups.clear();
    }

    pub fn upload(&mut self, g: &Gpu) {
        if self.vertices.is_empty() {
            return;
        }
        g.send();
        for p in self.pages.iter().filter(|p| !p.data.is_empty()) {
            g.queue.write_buffer(&p.buffer, 0, &p.data);
        }
        let b = self.vertex_buffer.get_or_insert_with(|| quad::Grow::new(g, gpu::BufferUsages::VERTEX, 4096));
        b.write(g, bytemuck::cast_slice(&self.vertices));
    }

    /// Room for a uniform block: its page and offset.
    fn block(&mut self, g: &Gpu, bytes: &[u8]) -> (usize, u32) {
        let need = bytes.len();
        let fits = |p: &Page| p.data.len().next_multiple_of(ALIGN) + need <= p.size;
        let page = self.pages.iter().position(fits).unwrap_or_else(|| {
            let size = need.max(PAGE);
            let buffer = g.device.create_buffer(&gpu::BufferDescriptor {
                label: Some("dux uniforms"),
                size: size as u64,
                usage: gpu::BufferUsages::UNIFORM | gpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.pages.push(Page { buffer, data: Vec::new(), size });
            self.pages.len() - 1
        });
        let data = &mut self.pages[page].data;
        data.resize(data.len().next_multiple_of(ALIGN), 0);
        let at = data.len() as u32;
        data.extend_from_slice(bytes);
        // Writes go in whole words.
        data.resize(data.len().next_multiple_of(4), 0);
        (page, at)
    }

    pub fn draw(&self, pass: &mut gpu::RenderPass<'_>, op: &ShaderOp) {
        let Some(vertices) = &self.vertex_buffer else { return };
        pass.set_pipeline(&op.pipeline);
        pass.set_bind_group(0, &op.group, op.offset.as_slice());
        pass.set_vertex_buffer(0, vertices.buffer.slice(..));
        pass.draw(op.vertices.clone(), 0..1);
    }
}

pub(crate) struct ShaderOp {
    pipeline: gpu::RenderPipeline,
    group: gpu::BindGroup,
    /// Of the uniform block, if there is one.
    offset: Option<u32>,
    vertices: std::ops::Range<u32>,
}

fn compile(device: &gpu::Device, p: &ShaderProgram) -> Result<Program, String> {
    let scope = device.push_error_scope(gpu::ErrorFilter::Validation);
    let vertex = quad::module(device, "dux shader vertex", p.vertex.as_deref().unwrap_or(DEFAULT_VERTEX));
    let fragment = quad::module(device, "dux shader", &p.fragment);
    let mut entries = Vec::new();
    if p.uniform_size > 0 {
        entries.push(gpu::BindGroupLayoutEntry {
            binding: p.uniform_binding,
            visibility: gpu::ShaderStages::VERTEX_FRAGMENT,
            ty: gpu::BindingType::Buffer {
                ty: gpu::BufferBindingType::Uniform,
                has_dynamic_offset: true,
                min_binding_size: None,
            },
            count: None,
        });
    }
    for s in &p.samplers {
        entries.push(quad::texture_entry(s.texture));
        entries.push(quad::sampler_entry(s.sampler));
    }
    let layout = device
        .create_bind_group_layout(&gpu::BindGroupLayoutDescriptor { label: Some("dux shader"), entries: &entries });
    let program = Program { pipelines: Default::default(), modules: (vertex, fragment), layout };
    program.pipeline(device, true);
    match block_on(scope.pop()) {
        Some(e) => Err(format!("a shader doesn't compile: {e}")),
        None => Ok(program),
    }
}

impl Program {
    fn pipeline(&self, device: &gpu::Device, blend: bool) -> gpu::RenderPipeline {
        let Self { pipelines, modules, layout } = self;
        let make = || {
            quad::pipeline(
                device,
                (&modules.0, "main"),
                (&modules.1, "main"),
                &[layout],
                &[Some(gpu::VertexBufferLayout {
                    array_stride: 24,
                    step_mode: gpu::VertexStepMode::Vertex,
                    attributes: &[
                        gpu::VertexAttribute { format: gpu::VertexFormat::Float32x4, offset: 0, shader_location: 0 },
                        gpu::VertexAttribute { format: gpu::VertexFormat::Float32x2, offset: 16, shader_location: 1 },
                    ],
                })],
                gpu::PrimitiveTopology::TriangleList,
                blend.then_some(gpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            )
        };
        pipelines[usize::from(blend)].get_or_init(make).clone()
    }
}

impl Flatten<'_> {
    pub(super) fn shader(&mut self, s: &ShaderCmd) {
        let bounds = self.m.map_rect(s.rect);
        // A vertex shader may move things into view.
        if s.rect.is_empty() || (s.program.vertex.is_none() && self.culled(bounds)) {
            return;
        }
        if self.clip.node == 0 {
            let op = self.shader_op(s, self.m, self.size);
            if let Some(op) = op {
                let area = if s.program.vertex.is_some() { self.clip.rect } else { self.reach(bounds) };
                self.push_step(Op::Shader { op, scissor: Some(self.clip.rect) }, area);
            }
            return;
        }
        // The program can't clip to a rounded or turned box, so it draws aside and a quad does.
        let c = self.clip.rect.map(f64::from);
        let r = bounds.intersect(Rect::new(c[0], c[1], c[2] - c[0], c[3] - c[1]));
        let (x, y) = (r.x.floor(), r.y.floor());
        let size = ((r.right().ceil() - x) as u32, (r.bottom().ceil() - y) as u32);
        if size.0 == 0 || size.1 == 0 {
            return;
        }
        let Some(op) = self.shader_op(s, Affine::translate(-x, -y).then_inner(self.m), size) else { return };
        let (view, bind, whole) = self.images.scratch(self.gpu, self.pipeline, size);
        self.scene.pass_of(view, size, Op::Shader { op, scissor: None });
        let (x, y, w, h) = (x as f32, y as f32, size.0 as f32, size.1 as f32);
        self.place_quad(
            Quad {
                m: [1.0, 0.0, 0.0, 1.0],
                rect: [x, y, x + w, y + h],
                fill: [1.0; 4],
                uv: [0.0, 0.0, w / whole.0 as f32, h / whole.1 as f32],
                clip: self.clip.rect,
                refs: [IMAGE, 0, self.clip.node, 0],
                ..bytemuck::Zeroable::zeroed()
            },
            Affine::IDENTITY,
            Some(bind),
        );
    }

    fn shader_op(&mut self, s: &ShaderCmd, m: Affine, target: (u32, u32)) -> Option<ShaderOp> {
        let p = &*s.program;
        if s.textures.len() != p.samplers.len() {
            self.problem(format!("a shader with {} samplers got {} textures", p.samplers.len(), s.textures.len()));
            return None;
        }
        let mut views: Vec<View> = Vec::with_capacity(s.textures.len());
        for (source, sampling) in &s.textures {
            // As Qt: transparent where there is no texture.
            let v = self.view(source, *sampling).unwrap_or_else(|| self.images.blank_view());
            views.push(v);
        }
        let made = self.shaders.programs.get(p);
        let program = match made.get()? {
            Ok(program) => program,
            Err(e) => {
                self.problem(e.clone());
                return None;
            }
        };
        let pipeline = program.pipeline(&self.gpu.device, s.blend);

        let clip = Affine([2.0 / f64::from(target.0), 0.0, 0.0, -2.0 / f64::from(target.1), -1.0, 1.0]).then_inner(m);
        let mut block = Vec::new();
        if p.uniform_size > 0 {
            block.extend_from_slice(&s.uniforms);
            block.resize(p.uniform_size as usize, 0);
            let mut put = |at: Option<u32>, values: &[f32]| {
                if let Some(at) = at
                    && let Some(to) = block.get_mut(at as usize..at as usize + values.len() * 4)
                {
                    to.copy_from_slice(bytemuck::cast_slice(values));
                }
            };
            let [a, b, c, d, e, f] = clip.0.map(|v| v as f32);
            put(p.matrix_offset, &[a, b, 0.0, 0.0, c, d, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, e, f, 0.0, 1.0]);
            put(p.opacity_offset, &[self.opacity]);
        }
        let (page, offset) = if block.is_empty() {
            (0, None)
        } else {
            let (page, at) = self.shaders.block(self.gpu, &block);
            (page, Some(at))
        };

        let from = self.shaders.vertices.len() as u32;
        let (nx, ny) = (s.mesh.0.max(1), s.mesh.1.max(1));
        let vertex = |i: u32, j: u32| {
            let (u, v) = (f64::from(i) / f64::from(nx), f64::from(j) / f64::from(ny));
            let mut at = dux_scene::Point::new(s.rect.x + s.rect.w * u, s.rect.y + s.rect.h * v);
            if p.vertex.is_none() {
                at = clip.map(at);
            }
            [at.x as f32, at.y as f32, 0.0, 1.0, u as f32, v as f32]
        };
        for j in 0..ny {
            for i in 0..nx {
                let [a, b, c, d] = [vertex(i, j), vertex(i + 1, j), vertex(i, j + 1), vertex(i + 1, j + 1)];
                self.shaders.vertices.extend([a, b, c, c, b, d]);
            }
        }
        let vertices = from..self.shaders.vertices.len() as u32;
        self.note(views.iter().fold(mix(p.hash, s.blend.into()), |h, v| mix(h, v.look())));
        self.note(hash(hash(0, &block), bytemuck::cast_slice(&self.shaders.vertices[from as usize..])));

        let key = (p.hash, page, views.iter().map(|v| v.key).collect::<Vec<_>>());
        let clock = self.shaders.clock;
        if let Some((group, used)) = self.shaders.groups.get_mut(&key) {
            *used = clock;
            return Some(ShaderOp { pipeline, group: group.clone(), offset, vertices });
        }
        let mut entries = Vec::new();
        if offset.is_some() {
            entries.push(gpu::BindGroupEntry {
                binding: p.uniform_binding,
                resource: gpu::BindingResource::Buffer(gpu::BufferBinding {
                    buffer: &self.shaders.pages[page].buffer,
                    offset: 0,
                    size: std::num::NonZeroU64::new(u64::from(p.uniform_size)),
                }),
            });
        }
        for (s, v) in p.samplers.iter().zip(&views) {
            let texture = gpu::BindingResource::TextureView(&v.view);
            entries.push(gpu::BindGroupEntry { binding: s.texture, resource: texture });
            entries
                .push(gpu::BindGroupEntry { binding: s.sampler, resource: gpu::BindingResource::Sampler(&v.sampler) });
        }
        let group = self.gpu.device.create_bind_group(&gpu::BindGroupDescriptor {
            label: Some("dux shader"),
            layout: &program.layout,
            entries: &entries,
        });
        self.shaders.groups.insert(key, (group.clone(), clock));
        Some(ShaderOp { pipeline, group, offset, vertices })
    }
}
