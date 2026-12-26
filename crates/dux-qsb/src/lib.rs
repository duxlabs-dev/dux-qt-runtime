//! Qt Quick ShaderEffect packs and Vulkan GLSL to validated WGSL.
//! Both stages export main. Group 0 binding 0 is the std140 block.
//! Combined sampler binding n (1..=499) becomes texture n and sampler n+500.
//! Default vertex (None): vec4 qt_Vertex at 0, vec2 qt_MultiTexCoord0 at 1,
//! vec2 qt_TexCoord0 out at 0. Custom vertices retain source locations and
//! Vulkan coordinates. Fragment color goes to location 0.
mod glsl;
mod pack;
mod spirv;
pub use dux_scene::{SamplerBinding, ShaderProgram};
use naga::{ScalarKind as Kind, ShaderStage, TypeInner as Ty};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{LazyLock, Mutex},
};

#[derive(Debug)]
pub struct Error(pub String);
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Error {}
impl From<&str> for Error {
    fn from(s: &str) -> Self {
        Self(s.into())
    }
}
type Result<T> = std::result::Result<T, Error>;
fn err(e: impl std::fmt::Display) -> Error {
    Error(e.to_string())
}
fn ensure(ok: bool, msg: &str) -> Result<()> {
    if ok { Ok(()) } else { Err(msg.into()) }
}
const LIMIT: usize = 16 << 20;
fn sampler_binding(n: u32) -> Result<u32> {
    ensure((1..500).contains(&n), "expected sampler binding 1..499")?;
    Ok(n + 500)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UniformType {
    Float,
    Int,
    Bool,
    Vec2,
    Vec3,
    Vec4,
    IVec2,
    IVec3,
    IVec4,
    Mat3,
    Mat4,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Uniform {
    pub name: String,
    pub ty: UniformType,
    pub offset: u32,
    pub array_len: Option<u32>,
    pub array_stride: u32,
}
fn kind(ty: &Ty) -> Result<UniformType> {
    use UniformType::*;
    Ok(match *ty {
        Ty::Scalar(s) => match s.kind {
            Kind::Float => Float,
            Kind::Sint => Int,
            Kind::Uint | Kind::Bool => Bool,
            _ => return Err("unsupported scalar".into()),
        },
        Ty::Vector { size, scalar } => match (scalar.kind, size as u8) {
            (Kind::Float, 2) => Vec2,
            (Kind::Float, 3) => Vec3,
            (Kind::Float, 4) => Vec4,
            (Kind::Sint, 2) => IVec2,
            (Kind::Sint, 3) => IVec3,
            (Kind::Sint, 4) => IVec4,
            _ => return Err("unsupported vector".into()),
        },
        Ty::Matrix { columns, rows, .. } if columns == rows => match columns as u8 {
            3 => Mat3,
            4 => Mat4,
            _ => return Err("unsupported matrix".into()),
        },
        _ => return Err("unsupported uniform type".into()),
    })
}
#[derive(Default)]
struct Layout {
    size: u32,
    fields: Vec<Uniform>,
    samplers: BTreeMap<u32, String>,
}
fn validate(
    m: &naga::Module,
) -> std::result::Result<naga::valid::ModuleInfo, Box<naga::WithSpan<naga::valid::ValidationError>>> {
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty()).validate(m)
}
fn compile(data: &[u8], stage: ShaderStage, layout: &mut Layout) -> Result<String> {
    ensure(data.len() <= LIMIT, "shader too large")?;
    let mut source = None;
    let (m, names) = if data.first() == Some(&0) || data.starts_with(&[1, 0, 0, 0]) {
        pack::parse(data, stage)?
    } else {
        let text = glsl::prepare(std::str::from_utf8(data).map_err(err)?)?;
        let module = naga::front::glsl::Frontend::default()
            .parse(&stage.into(), &text)
            .map_err(|e| Error(e.emit_to_string(&text)))?;
        source = Some(text);
        (module, Default::default())
    };
    ensure(m.entry_points.iter().any(|e| e.stage == stage && e.name == "main"), "missing main")?;
    for (_, g) in m.global_variables.iter() {
        let Some(b) = g.binding else { continue };
        ensure(b.group == 0, "expected set 0")?;
        match &m.types[g.ty].inner {
            Ty::Struct { members, span } if g.space == naga::AddressSpace::Uniform => {
                ensure(b.binding == 0, "expected uniform block at 0")?;
                layout.size = layout.size.max(*span);
                let mut fields = vec![];
                for (i, member) in members.iter().enumerate() {
                    let name = if let Some((name, offset)) = names.members.get(i) {
                        ensure(*offset == member.offset, "QSB offset mismatch")?;
                        name.clone()
                    } else {
                        member.name.clone().ok_or("missing uniform name")?
                    };
                    let (ty, array_len, array_stride) = match m.types[member.ty].inner {
                        Ty::Array { base, size: naga::ArraySize::Constant(n), stride } => (base, Some(n.get()), stride),
                        _ => (member.ty, None, 0),
                    };
                    fields.push(Uniform {
                        name,
                        ty: kind(&m.types[ty].inner)?,
                        offset: member.offset,
                        array_len,
                        array_stride,
                    });
                }
                ensure(
                    layout.fields.starts_with(&fields) || fields.starts_with(&layout.fields),
                    "incompatible stage uniforms",
                )?;
                if fields.len() > layout.fields.len() {
                    layout.fields = fields;
                }
            }
            Ty::Image { .. } => {
                sampler_binding(b.binding)?;
                let name = names.textures.get(&b.binding).or(g.name.as_ref()).ok_or("missing texture name")?.clone();
                if let Some(old) = layout.samplers.insert(b.binding, name.clone()) {
                    ensure(old == name, "incompatible stage samplers")?;
                }
            }
            Ty::Sampler { .. } => {}
            _ => return Err("unsupported resource".into()),
        }
    }
    let info = validate(&m).map_err(|e| {
        Error(match source {
            Some(text) => e.emit_to_string(&text),
            None => format!("{e:?}"),
        })
    })?;
    let wgsl = naga::back::wgsl::write_string(&m, &info, naga::back::wgsl::WriterFlags::empty()).map_err(err)?;
    let wgsl = if layout.fields.iter().any(|f| f.array_len.is_some()) { glsl::pad_arrays(wgsl)? } else { wgsl };
    Ok(wgsl)
}
const DEFAULT: &[u8] = b"#version 440
layout(location=0) in vec2 qt_TexCoord0;
layout(location=0) out vec4 color;
layout(std140,binding=0) uniform buf{mat4 qt_Matrix;float qt_Opacity;} ubuf;
layout(binding=1) uniform sampler2D source;
void main(){color=texture(source,qt_TexCoord0)*ubuf.qt_Opacity;}";
fn build(vertex: Option<&[u8]>, fragment: Option<&[u8]>, hash: u64) -> Result<(ShaderProgram, Vec<Uniform>)> {
    let mut l = Layout::default();
    let vertex = vertex.map(|v| compile(v, ShaderStage::Vertex, &mut l)).transpose()?;
    let fragment = compile(fragment.unwrap_or(DEFAULT), ShaderStage::Fragment, &mut l)?;
    let vertex = vertex.map(|v| finish(v, &l)).transpose()?;
    let fragment = finish(fragment, &l)?;
    let offset = |n: &str| l.fields.iter().find(|f| f.name == n).map(|f| f.offset);
    let samplers = l
        .samplers
        .into_iter()
        .map(|(texture, name)| SamplerBinding { texture, name, sampler: texture + 500 })
        .collect();
    Ok((
        ShaderProgram {
            vertex,
            fragment,
            hash,
            uniform_size: l.size,
            uniform_binding: 0,
            matrix_offset: offset("qt_Matrix"),
            opacity_offset: offset("qt_Opacity"),
            samplers,
        },
        l.fields,
    ))
}
type Cache = HashMap<[u8; 32], (ShaderProgram, Vec<Uniform>)>;
static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Default::default);
fn cached<T>(
    vertex: Option<&[u8]>,
    fragment: Option<&[u8]>,
    get: impl FnOnce(&ShaderProgram, &[Uniform]) -> T,
) -> Result<T> {
    let mut h = Sha256::new();
    for part in [vertex, fragment] {
        h.update(part.map_or(u64::MAX, |p| p.len() as u64).to_le_bytes());
        h.update(part.unwrap_or_default());
    }
    let key: [u8; 32] = h.finalize().into();
    let mut cache = CACHE.lock().unwrap_or_else(|p| p.into_inner());
    if let std::collections::hash_map::Entry::Vacant(slot) = cache.entry(key) {
        let hash = u64::from_le_bytes(key[..8].try_into().unwrap());
        slot.insert(
            std::panic::catch_unwind(|| build(vertex, fragment, hash))
                .map_err(|_| Error::from("malformed shader"))??,
        );
    }
    let (p, u) = &cache[&key];
    Ok(get(p, u))
}
/// Convert a vertex and fragment pair. A missing vertex stays implicit. A missing
/// fragment samples `source` at binding 1 and multiplies by `qt_Opacity`.
/// Successful conversions are shared with [`uniforms`] for the process lifetime.
pub fn load(vertex: Option<&[u8]>, fragment: Option<&[u8]>) -> Result<ShaderProgram> {
    cached(vertex, fragment, |p, _| ShaderProgram {
        vertex: p.vertex.clone(),
        fragment: p.fragment.clone(),
        samplers: p.samplers.clone(),
        ..*p
    })
}
/// [`load`] without the process's cache, which would only grow.
#[cfg(fuzzing)]
pub fn convert(vertex: Option<&[u8]>, fragment: Option<&[u8]>) -> Result<(ShaderProgram, Vec<Uniform>)> {
    build(vertex, fragment, 0)
}
/// Members in block order. Offsets and strides are in bytes. A non-array has
/// no length and a zero stride. Matrices have column stride 16. Write booleans
/// as u32 (0 or 1). Qt lowers bool to uint, so uint slots are treated as bool.
pub fn uniforms(vertex: Option<&[u8]>, fragment: Option<&[u8]>) -> Result<Vec<Uniform>> {
    cached(vertex, fragment, |_, u| u.to_vec())
}
// wgpu's inferred layout requires equal minimum binding sizes across stages.
// A ShaderEffect vertex often declares only the matrix and opacity prefix.
fn finish(mut wgsl: String, layout: &Layout) -> Result<String> {
    let parse = |s: &str| naga::front::wgsl::parse_str(s).map_err(|e| Error(e.emit_to_string(s)));
    let original_len = wgsl.len();
    let mut parsed = parse(&wgsl)?;
    for (_, g) in parsed.global_variables.iter() {
        if g.space != naga::AddressSpace::Uniform {
            continue;
        }
        let ty = &parsed.types[g.ty];
        let Ty::Struct { members, span } = &ty.inner else { return Err("expected uniform struct".into()) };
        for (m, f) in members.iter().zip(&layout.fields) {
            ensure(m.offset == f.offset, "WGSL changed uniform offset")?;
            if let Ty::Array { stride, .. } = parsed.types[m.ty].inner {
                ensure(stride == f.array_stride, "WGSL changed array stride")?;
            }
        }
        if *span < layout.size {
            let last = members.last().ok_or("empty uniform block")?;
            let name = ty.name.as_deref().ok_or("unnamed uniform block")?;
            let field = last.name.as_deref().ok_or("unnamed uniform field")?;
            let start = wgsl.find(&format!("struct {name} {{")).ok_or("missing uniform struct")?;
            let pos = wgsl[start..].find(&format!(" {field}:")).ok_or("missing uniform field")?;
            wgsl.insert_str(start + pos + 1, &format!("@size({}) ", layout.size - last.offset));
        }
        break;
    }
    if original_len != wgsl.len() {
        parsed = parse(&wgsl)?;
    }
    validate(&parsed).map_err(|e| Error(e.emit_to_string(&wgsl)))?;
    Ok(wgsl)
}
