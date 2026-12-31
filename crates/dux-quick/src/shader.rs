//! ShaderEffect properties mapped to the reflected uniform block and sampler bindings.
use crate::{
    decode, image,
    item::{self, ITEM, Visual},
    shared_names::{BORDER_IMAGE_MESH, SHADER_EFFECT_MESH},
    texture, worker,
};
use dux_engine::{Atom, Engine, Native, Obj, Slot, Ty, Value, class};
use dux_qsb::{Uniform, UniformType};
use dux_scene::{Cmd, DisplayList, Pixels, Sampling, ShaderCmd, ShaderProgram, Size, TextureSource};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

class! {
    pub SHADER "ShaderEffect":ITEM,mod shader{
        state: |o|{o.set_quiet(shader::MESH,Value::IntSize(Size::new(1.,1.)));Rc::new(State::default())};
        props{
            FRAGMENT "fragmentShader":Ty::Url;
            VERTEX "vertexShader":Ty::Url;
            BLEND "blending":Ty::Bool=>Def::Bool(true);
            MESH "mesh":Ty::Var;
            CULL "cullMode":Ty::Enum("CullMode");
            LOG "log":Ty::String,flag::READONLY;
            STATUS "status":Ty::Enum("Status"),flag::READONLY=>Def::Num(1.);
            ATLAS "supportsAtlasTextures":Ty::Bool;
        }
        enums{
            "CullMode"{NoCulling=0,BackFaceCulling=1,FrontFaceCulling=2}
            "Status"{Compiled=0,Uncompiled=1,Error=2}
        }
    }
}
class! {
    pub GRID "GridMesh":SHADER_EFFECT_MESH,mod grid{
        state: |o|{o.set_quiet(grid::SIZE,Value::IntSize(Size::new(1.,1.)));Rc::new(Grid)};
        tells: true;
        props{ SIZE "resolution":Ty::IntSize; }
        signals {
            GEOMETRY_CHANGED "geometryChanged";
        }
    }
}
struct Grid;
impl Native for Grid {
    fn announced(&self, o: &Obj, _: Slot) {
        o.emit(grid::GEOMETRY_CHANGED, &[]);
    }
}
#[derive(Default)]
struct State {
    generation: Cell<u64>,
    program: RefCell<Option<Rc<Compiled>>>,
    listeners: RefCell<Vec<u64>>,
    grid: Cell<Option<u64>>,
}
struct Compiled {
    program: Rc<ShaderProgram>,
    uniforms: Vec<Uniform>,
}
type Program = Result<(ShaderProgram, Vec<Uniform>), String>;
fn compile(v: Option<&[u8]>, f: Option<&[u8]>) -> Program {
    let p = dux_qsb::load(v, f).map_err(|e| e.to_string())?;
    let fields = dux_qsb::uniforms(v, f).map_err(|e| e.to_string())?;
    Ok((p, fields))
}
fn read(path: &str) -> Result<Option<dux_scene::Buffer>, String> {
    if path.is_empty() {
        return Ok(None);
    }
    if let Some(text) = crate::graphical_effects::shader(path) {
        return Ok(Some(dux_scene::Buffer::copy_of(text.as_bytes())));
    }
    decode::read(&decode::path(path)?).map(Some).map_err(|e| format!("{path}: {e}"))
}
impl State {
    fn load(&self, o: &Obj) {
        let generation = o.engine().next_id();
        self.generation.set(generation);
        self.program.take();
        for id in self.listeners.take() {
            o.disconnect(id);
        }
        o.set_together(&[(shader::STATUS, 1.into()), (shader::LOG, Value::str(""))]);
        let url = |s| {
            let v = o.string(s);
            if v.is_empty() { String::new() } else { image::resolve(o, &v) }
        };
        let (v, f) = (url(shader::VERTEX), url(shader::FRAGMENT));
        let done = worker::reply(o, move |o, r: Program| {
            let state = o.state::<State>().unwrap();
            if state.generation.get() != generation {
                return;
            }
            match r {
                Ok((program, uniforms)) => {
                    let ours = |name: &str| {
                        matches!(name, "qt_Matrix" | "qt_Opacity")
                            || name.starts_with("qt_SubRect_")
                            || o.ty().slot(Atom::new(name)).is_some()
                    };
                    for u in uniforms.iter().filter(|u| !ours(&u.name)) {
                        o.warn(&format!("no property for uniform {}", u.name));
                    }
                    // Uniforms may be inherited Item properties or aliases. Listen to
                    // their notifications, including changes forwarded by an alias.
                    for name in uniforms.iter().map(|u| &u.name).chain(program.samplers.iter().map(|b| &b.name)) {
                        if let Some(slot) = o.ty().slot(Atom::new(name)) {
                            let id = o.on(item::changed(slot), |o, _| item::update(o));
                            state.listeners.borrow_mut().push(id);
                        }
                    }
                    *state.program.borrow_mut() = Some(Rc::new(Compiled { program: Rc::new(program), uniforms }));
                    o.set(shader::STATUS, 0)
                }
                Err(e) => o.set_together(&[(shader::LOG, Value::str(e)), (shader::STATUS, 2.into())]),
            }
            item::update(o)
        });
        let maker = crate::host::platform(o.engine()).and_then(|p| p.shaders());
        worker::submit(move || {
            let made = (|| compile(read(&v)?.as_deref(), read(&f)?.as_deref()))();
            let ahead = maker.zip(made.as_ref().ok().map(|(p, _)| p.clone()));
            done(made);
            // While the rest of what it is in is put together, which often takes longer.
            if let Some((maker, program)) = ahead {
                maker.make(&program);
            }
        });
    }
}
impl Native for State {
    fn begin(&self, o: &Obj) {
        item::set_visual(o, &Draw)
    }
    fn complete(&self, o: &Obj) {
        self.load(o)
    }
    fn changed(&self, o: &Obj, s: Slot, old: &Value) {
        if s == shader::MESH
            && let Some(id) = self.grid.take()
            && let Some(g) = old.as_object()
        {
            g.disconnect(id);
        }
        if s == shader::MESH
            && let Some(g) = o.obj(s)
            && g.is_class(&GRID)
        {
            let w = o.downgrade();
            let id = g.on(item::changed(grid::SIZE), move |_, _| {
                if let Some(o) = w.upgrade() {
                    item::update(&o)
                }
            });
            self.grid.set(Some(id));
        }
        if s == shader::MESH && o.obj(s).is_some_and(|m| m.is_class(&BORDER_IMAGE_MESH)) {
            o.warn("a BorderImageMesh is not supported yet, the effect is drawn on a plain rectangle")
        }
        if s == shader::CULL && o.num(s) != 0. {
            o.warn("face culling is not supported by this renderer")
        }
        if o.is_complete() && matches!(s, shader::FRAGMENT | shader::VERTEX) {
            self.load(o)
        }
        if (shader::FRAGMENT..=shader::ATLAS).contains(&s) {
            item::update(o)
        }
    }
}
fn mesh(o: &Obj) -> (u32, u32) {
    let size = match o.get(shader::MESH) {
        Value::Object(g) if g.is_class(&GRID) => g.get(grid::SIZE),
        Value::String(s) => s.split_once('x').map_or(Value::Undefined, |(a, b)| {
            Value::IntSize(Size::new(a.parse().unwrap_or(1.), b.parse().unwrap_or(1.)))
        }),
        s => s,
    };
    if let Some(s) = size.as_size() { ((s.w as u32).max(1), (s.h as u32).max(1)) } else { (1, 1) }
}
fn write(bytes: &mut [u8], ty: &UniformType, v: &Value) {
    use UniformType::*;
    let mut put = |i: usize, n: [u8; 4]| {
        if let Some(dst) = bytes.get_mut(4 * i..4 * i + 4) {
            dst.copy_from_slice(&n)
        }
    };
    match (ty, v) {
        (Bool, _) => put(0, u32::from(v.truthy()).to_le_bytes()),
        (Int, _) => put(0, (v.number() as i32).to_le_bytes()),
        (Mat3 | Mat4, Value::Matrix(m)) => {
            let n = if *ty == Mat3 { 3 } else { 4 };
            for col in 0..n {
                for row in 0..n {
                    put(col * 4 + row, m[row * 4 + col].to_le_bytes())
                }
            }
        }
        _ => {
            let n = match ty {
                Vec2 | IVec2 => 2,
                Vec3 | IVec3 => 3,
                Vec4 | IVec4 => 4,
                _ => 1,
            };
            let data = match v {
                Value::Color(c) => [c.r * c.a, c.g * c.a, c.b * c.a, c.a],
                Value::Vec2([x, y]) => [*x, *y, 0., 0.],
                Value::Vec3([x, y, z]) => [*x, *y, *z, 0.],
                Value::Vec4(a) => *a,
                Value::Quat([w, x, y, z]) => [*x, *y, *z, *w],
                Value::Size(s) | Value::IntSize(s) => [s.w as f32, s.h as f32, 0., 0.],
                Value::Point(p) => [p.x as f32, p.y as f32, 0., 0.],
                Value::Rect(r) => [r.x as f32, r.y as f32, r.w as f32, r.h as f32],
                Value::Array(a) => std::array::from_fn(|i| a.get(i).map_or(0., |x| x.number() as f32)),
                _ => [v.number() as f32, 0., 0., 0.],
            };
            for (i, x) in data.into_iter().take(n).enumerate() {
                put(i, if matches!(ty, IVec2 | IVec3 | IVec4) { (x as i32).to_le_bytes() } else { x.to_le_bytes() })
            }
        }
    }
}
fn uniform(o: &Obj, u: &Uniform, bytes: &mut [u8]) {
    if matches!(u.name.as_str(), "qt_Matrix" | "qt_Opacity") {
        return;
    }
    let Some(s) = o.ty().slot(Atom::new(&u.name)) else {
        // Every texture in the scene occupies its entire allocation.
        if u.name.starts_with("qt_SubRect_")
            && let Some(dst) = bytes.get_mut(u.offset as usize..)
        {
            write(dst, &u.ty, &Value::Vec4([0., 0., 1., 1.]))
        }
        return;
    };
    let value = match crate::animator::sample(o, s).map(Value::Number).unwrap_or_else(|| o.get(s)) {
        Value::Js(js) => o.engine().js().unpack(&js, Ty::Array).unwrap_or_default(),
        v => v,
    };
    if let (Some(n), Value::Array(a)) = (u.array_len, &value) {
        for (i, v) in a.iter().take(n as usize).enumerate() {
            let at = u.offset as usize + i * u.array_stride as usize;
            if let Some(bytes) = bytes.get_mut(at..) {
                write(bytes, &u.ty, v)
            }
        }
    } else if let Some(bytes) = bytes.get_mut(u.offset as usize..) {
        write(bytes, &u.ty, &value)
    }
}
pub(crate) struct Draw;
impl Visual for Draw {
    fn paint(&self, o: &Obj, l: &mut DisplayList) {
        let Some(c) = o.state::<State>().unwrap().program.borrow().clone() else {
            if o.num(shader::STATUS) == 1. && !item::local_rect(o).is_empty() {
                item::incomplete(o);
            }
            return;
        };
        let mut uniforms = vec![0; c.program.uniform_size as usize];
        for u in &c.uniforms {
            uniform(o, u, &mut uniforms)
        }
        let textures = c
            .program
            .samplers
            .iter()
            .map(|b| {
                let input = match o.ty().slot(Atom::new(&b.name)) {
                    Some(slot) => o.obj(slot),
                    None => texture::layer_input(o, &b.name),
                };
                input.and_then(|p| texture::sample(&p, o, l)).unwrap_or_else(|| {
                    (
                        TextureSource::Pixels(Rc::new(Pixels { width: 1, height: 1, rgba: vec![0; 4].into() })),
                        Sampling::default(),
                    )
                })
            })
            .collect();
        l.cmds.push(Cmd::from(ShaderCmd {
            program: c.program.clone(),
            rect: item::local_rect(o),
            uniforms,
            textures,
            blend: o.flag(shader::BLEND),
            mesh: mesh(o),
        }))
    }
}
pub fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("ShaderEffect", &SHADER), ("GridMesh", &GRID)])
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::create;
    #[test]
    fn uniform_animator_updates_the_shader_before_the_property() {
        use crate::clock;
        use std::time::Duration;

        let start = clock::Frozen::new();
        let o = create(
            "import QtQuick
            ShaderEffect {
                id: fx
                property real progress: 0
                UniformAnimator { target: fx; uniform: 'progress'; from: 0; to: 1; duration: 100; running: true }
            }",
        );
        item::set_root(&o, || {});
        let progress =
            Uniform { name: "progress".into(), ty: UniformType::Float, offset: 0, array_len: None, array_stride: 0 };
        let mut bytes = [0; 4];
        for ms in [25, 50, 100] {
            clock::tick(o.engine(), start.0 + Duration::from_millis(ms));
            uniform(&o, &progress, &mut bytes);
            assert_eq!(f32::from_le_bytes(bytes), ms as f32 / 100.);
            assert_eq!(o.get_named("progress").unwrap().number(), if ms == 100 { 1. } else { 0. });
        }
        o.destroy();
    }

    #[test]
    fn a_shader_taking_over_a_visible_source_does_not_flash_an_empty_frame() {
        let w = create(
            "import QtQuick
            Window {
                visible: true
                property bool reveal: false
                Rectangle { id: picture; anchors.fill: parent; color: 'blue' }
                Loader {
                    anchors.fill: parent
                    active: reveal
                    sourceComponent: ShaderEffect {
                        property var source: ShaderEffectSource { sourceItem: picture; hideSource: true }
                    }
                }
            }",
        );
        let scene = crate::window::scene_of(&w).unwrap();
        scene.set_size(Size::new(80., 60.));
        assert!(scene.take().is_some());
        w.set(w.ty().slot(Atom::new("reveal")).unwrap(), true);
        let loader = item::children(scene.content()).remove(1);
        let effect = loader.obj(crate::loader::loader::CONTENT).unwrap();
        assert_eq!(effect.num(shader::STATUS), 1.);
        assert!(scene.take().is_none());
        scene.mark();
        assert!(scene.take().is_none());
        wait(&effect);
        assert!(scene.take().is_some());
        assert_eq!(draw(&effect).textures.len(), 1);
    }

    #[test]
    fn hidden_or_failed_shaders_do_not_hold_back_a_frame() {
        let w = create(
            "import QtQuick
            Window {
                visible: true
                Rectangle { anchors.fill: parent }
                ShaderEffect { anchors.fill: parent; fragmentShader: 'missing.qsb' }
            }",
        );
        let scene = crate::window::scene_of(&w).unwrap();
        scene.set_size(Size::new(80., 60.));
        let effect = item::children(scene.content()).remove(1);
        assert!(scene.take().is_none());
        assert!(!scene.is_dirty());
        effect.set(item::item::VISIBLE, false);
        assert!(scene.take().is_some());
        effect.set(item::item::VISIBLE, true);
        assert!(scene.take().is_none());
        wait(&effect);
        assert_eq!(effect.num(shader::STATUS), 2.);
        assert!(scene.take().is_some());
    }

    #[test]
    fn reflected_block() {
        let f = include_bytes!("../../dux-qsb/tests/data/612.frag.qsb");
        let (p, fields) = compile(None, Some(f)).unwrap();
        let o = create(
            "import QtQuick\nShaderEffect{property var weights:[0.5,0.75]; property point offset: Qt.point(2,3); property matrix4x4 basis; mesh:GridMesh{resolution:Qt.size(3,5)}}",
        );
        let mut bytes = vec![0; p.uniform_size as usize];
        for u in &fields {
            uniform(&o, u, &mut bytes)
        }
        assert_eq!(&bytes[80..84], &0.5_f32.to_le_bytes());
        assert_eq!(&bytes[96..100], &0.75_f32.to_le_bytes());
        assert_eq!(&bytes[112..116], &2_i32.to_le_bytes());
        assert_eq!(mesh(&o), (3, 5));
    }

    #[test]
    fn a_uniform_without_a_property_is_told_once() {
        let o = create(concat!(
            "import QtQuick\nShaderEffect { width: 9; height: 9; property var weights; property point offset; fragmentShader: 'file://",
            env!("CARGO_MANIFEST_DIR"),
            "/../dux-qsb/tests/data/612.frag.qsb' }"
        ));
        let told = Rc::new(RefCell::new(Vec::new()));
        let to = told.clone();
        o.engine().on_warning(move |w| to.borrow_mut().push(w.to_string()));
        wait(&o);
        assert_eq!(o.num(shader::STATUS), 0.);
        for _ in 0..3 {
            item::update(&o);
            draw(&o);
        }
        let told = told.borrow();
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(told[0].contains("no property for uniform basis"), "{told:?}");
    }

    fn wait(o: &Obj) {
        // Another thread makes it, which may have to wait for its turn on a busy machine.
        let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while std::time::Instant::now() < until {
            o.engine().poll();
            if o.num(shader::STATUS) != 1. {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        panic!("no shader result");
    }
    fn draw(o: &Obj) -> ShaderCmd {
        let list = item::tree(o);
        let own = &list;
        let Some(Cmd::Shader(cmd)) = own.cmds.last() else { panic!() };
        (**cmd).clone()
    }
    #[test]
    fn layer_supplies_undeclared_sampler() {
        let o = create(
            "import QtQuick
            Rectangle {
                id: layerItem
                width: 40; height: 20
                property var shader
                layer.enabled: true
                layer.effect: ShaderEffect { Component.onCompleted: layerItem.shader = this }
            }",
        );
        let shader = o.get_named("shader").unwrap().as_object().unwrap().clone();
        wait(&shader);
        assert!(matches!(draw(&shader).textures[0].0, TextureSource::Texture(_)));
    }

    #[test]
    fn load_packs_and_refresh_bindings() {
        let o = create(
            "import QtQuick
            ShaderEffect {
                width:40; height:20; blending:false; supportsAtlasTextures:true
                property var source: ShaderEffectSource {sourceItem:Rectangle {width:8; height:4}}
                property var weights:[0.5, 0.75]
                property point offset: Qt.point(2,3)
                property matrix4x4 basis
                mesh:GridMesh{resolution:Qt.size(3,5)}
                fragmentShader: 'missing.qsb'
            }",
        );
        wait(&o);
        assert_eq!(o.num(shader::STATUS), 2.);
        assert!(o.string(shader::LOG).contains("missing.qsb"));
        let pack = |ext: &str| {
            Value::Url(format!("file://{}/../dux-qsb/tests/data/612.{ext}.qsb", env!("CARGO_MANIFEST_DIR")).into())
        };
        o.set(shader::FRAGMENT, pack("frag"));
        o.set(shader::VERTEX, pack("vert"));
        wait(&o);
        assert_eq!(o.num(shader::STATUS), 0., "{}", o.string(shader::LOG));
        assert!(o.string(shader::LOG).is_empty());
        let cmd = draw(&o);
        assert!(cmd.program.vertex.is_some());
        assert!(!cmd.blend);
        assert_eq!(cmd.mesh, (3, 5));
        assert!(matches!(cmd.textures[0].0, TextureSource::Texture(_)));
        assert_eq!(&cmd.uniforms[68..72], &1u32.to_le_bytes());
        o.set(item::item::ENABLED, false);
        assert_eq!(&draw(&o).uniforms[68..72], &0u32.to_le_bytes());
        o.obj(shader::MESH).unwrap().set(grid::SIZE, Value::IntSize(Size::new(4., 6.)));
        assert_eq!(draw(&o).mesh, (4, 6));
        let layer = Obj::of(o.engine(), &crate::rectangle::RECTANGLE);
        item::set_size(&layer, 8., 8.);
        layer.obj(item::item::LAYER).unwrap().set(item::layer::ENABLED, true);
        o.set(o.ty().slot(Atom::new("source")).unwrap(), Value::Object(layer));
        let TextureSource::Texture(id) = draw(&o).textures[0].0 else { panic!() };
        assert!(matches!(cmd.textures[0].0,TextureSource::Texture(old) if id!=old));
    }

    #[test]
    fn default_shader_samples_loaded_image() {
        let o = create(concat!(
            "import QtQuick
ShaderEffect {width:40; height:20; property Image source: Image {visible:false; smooth:false; mipmap:true; source:'file://",
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/conformance/quick/visual_image/sample.svg'}}"
        ));
        wait(&o);
        for _ in 0..30_000 {
            o.engine().poll();
            let cmd = draw(&o);
            if let (source @ TextureSource::Picture(_), sampling) = &cmd.textures[0]
                && let Some((40, height)) = source.size()
            {
                assert_eq!(height, 20);
                assert!(sampling.mipmap && !sampling.smooth);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        panic!("no texture");
    }
}
