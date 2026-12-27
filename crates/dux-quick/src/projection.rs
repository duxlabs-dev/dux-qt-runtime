//! Item coordinates are affine except for rotations out of the plane.
//! Keep the homogeneous row out of ordinary scene commands.
use dux_scene::{
    Affine, Cmd, DisplayList, Point, Rect, SamplerBinding, Sampling, ShaderCmd, ShaderProgram, TextureDef,
    TextureSource,
};
use glam::DMat3;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Projection(pub(crate) [f64; 6], pub(crate) [f64; 3]);

const FLAT: [f64; 3] = [0., 0., 1.];

impl Default for Projection {
    fn default() -> Self {
        Affine::IDENTITY.into()
    }
}

impl From<Affine> for Projection {
    fn from(a: Affine) -> Self {
        Self(a.0, FLAT)
    }
}

impl Projection {
    fn matrix(self) -> DMat3 {
        let [a, b, c, d, e, f] = self.0;
        let [g, h, i] = self.1;
        DMat3::from_cols_array(&[a, b, g, c, d, h, e, f, i])
    }

    fn from_matrix(m: DMat3) -> Self {
        let [a, b, g, c, d, h, e, f, i] = m.to_cols_array();
        Self([a, b, c, d, e, f], [g, h, i])
    }

    pub fn affine(self) -> Option<Affine> {
        (self.1 == FLAT).then_some(Affine(self.0))
    }

    pub fn then_inner(self, inner: impl Into<Self>) -> Self {
        let inner = inner.into();
        if let (Some(a), Some(b)) = (self.affine(), inner.affine()) {
            return a.then_inner(b).into();
        }
        Self::from_matrix(self.matrix() * inner.matrix())
    }

    pub fn inverse(self) -> Option<Self> {
        if let Some(a) = self.affine() {
            return a.inverse().map(Into::into);
        }
        let m = self.matrix();
        (m.determinant().abs() > 1e-14).then(|| Self::from_matrix(m.inverse()))
    }

    pub fn map(self, p: Point) -> Point {
        let q = Affine(self.0).map(p);
        if self.1 == FLAT {
            return q;
        }
        let [g, h, i] = self.1;
        let w = g * p.x + h * p.y + i;
        Point::new(q.x / w, q.y / w)
    }

    pub fn map_rect(self, r: Rect) -> Rect {
        if let Some(a) = self.affine() {
            return a.map_rect(r);
        }
        let corners = [(r.x, r.y), (r.right(), r.y), (r.x, r.bottom()), (r.right(), r.bottom())]
            .map(|(x, y)| self.map(Point::new(x, y)));
        let mut lo = corners[0];
        let mut hi = lo;
        for p in &corners[1..] {
            lo.x = lo.x.min(p.x);
            lo.y = lo.y.min(p.y);
            hi.x = hi.x.max(p.x);
            hi.y = hi.y.max(p.y);
        }
        Rect::new(lo.x, lo.y, hi.x - lo.x, hi.y - lo.y)
    }

    /// Keep w until rasterization so the sampler interpolates in item space.
    pub(crate) fn draw(self, def: TextureDef) -> Rc<DisplayList> {
        let [a, b, c, d, e, f] = self.0;
        let [g, h, i] = self.1;
        let warp = [a, b, 0., g, c, d, 0., h, 0., 0., 1., 0., e, f, 0., i];
        let mut uniforms = vec![0; 64];
        uniforms.extend(warp.into_iter().flat_map(|x| (x as f32).to_ne_bytes()));
        let draw = ShaderCmd {
            program: PROGRAM.with(Rc::clone),
            rect: def.source_rect,
            uniforms,
            textures: vec![(TextureSource::Texture(def.id), Sampling::default())],
            blend: true,
            mesh: (1, 1),
        };
        Rc::new(DisplayList { cmds: vec![Cmd::from(def), Cmd::from(draw)] })
    }
}

const BLOCK: &str = "
struct Block { clip: mat4x4<f32>, warp: mat4x4<f32>, opacity: f32 }
@group(0) @binding(0) var<uniform> u: Block;
";

thread_local! {
    static PROGRAM: Rc<ShaderProgram> = Rc::new(ShaderProgram {
        hash: u64::from_be_bytes(*b"dux-tilt"),
        uniform_binding: 0, uniform_size: 144, matrix_offset: Some(0), opacity_offset: Some(128),
        samplers: vec![SamplerBinding { name:"card".into(), texture:1, sampler:2 }],
        vertex: Some(BLOCK.to_owned() + "
struct Vertex { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> }
@vertex fn main(@location(0) pos: vec4<f32>, @location(1) uv: vec2<f32>) -> Vertex {
    return Vertex(u.clip * (u.warp * pos), uv);
}"),
        fragment: BLOCK.to_owned() + "
@group(0) @binding(1) var card: texture_2d<f32>;
@group(0) @binding(2) var filtering: sampler;
@fragment fn main(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    return textureSample(card, filtering, uv) * u.opacity;
}",
    });
}
