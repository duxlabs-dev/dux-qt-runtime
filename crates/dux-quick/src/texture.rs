//! Textures shared by Item.layer, ShaderEffectSource and the effects that sample them.
use crate::{
    image,
    item::{self, ITEM, Visual, layer},
};
use dux_engine::{Atom, Engine, Error, Making, Native, Obj, Slot, Value, WeakObj, class};
use dux_scene::{
    Affine, Cmd, Color, DisplayList, ImageCmd, Paint, Rect, Sampling, TextureDef, TextureId, TextureSource, Wrap,
};
use item::item as base;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

class! {
    pub SOURCE "ShaderEffectSource":ITEM,mod source{
        state: |_|Rc::new(Source::default());
        props{
            WRAP "wrapMode":Ty::Enum("WrapMode");
            ITEM "sourceItem":Ty::Object("Item");
            RECT "sourceRect":Ty::Rect;
            SIZE "textureSize":Ty::IntSize;
            FORMAT "format":Ty::Enum("Format")=>Def::Num(1.);
            LIVE "live":Ty::Bool=>Def::Bool(true);
            HIDE "hideSource":Ty::Bool;
            MIPMAP "mipmap":Ty::Bool;
            RECURSIVE "recursive":Ty::Bool;
            MIRROR "textureMirroring":Ty::Enum("TextureMirroring")=>Def::Num(2.);
            SAMPLES "samples":Ty::Int;
        }
        signals{UPDATED "scheduledUpdateCompleted";}
        methods{"scheduleUpdate"=>|o,_|{
            o.state::<Source>().unwrap().scheduled.set(true);item::update(o);Ok(Value::Undefined)
        };}
        enums{
            "WrapMode"{ClampToEdge=0,RepeatHorizontally=1,RepeatVertically=2,Repeat=3}
            "Format"{RGBA8=1,RGBA16F=2,RGBA32F=3,Alpha=1,RGB=1,RGBA=1}
            "TextureMirroring"{NoMirroring=0,MirrorHorizontally=1,MirrorVertically=2}
        }
    }
}

#[derive(Default)]
pub(crate) struct Capture {
    last: RefCell<Option<TextureDef>>,
    /// The list of `last` is nobody else's.
    own: Cell<bool>,
    mirror: Cell<i32>,
    raw: RefCell<Option<Rc<DisplayList>>>,
}
pub(crate) fn observe(source: &Obj, consumer: &Obj) {
    if source == consumer {
        return;
    }
    let mut list = item::state(source).consumers().borrow_mut();
    list.retain(|w| w.upgrade().is_some());
    if !list.iter().any(|w| w.is(consumer)) {
        item::new_revision();
        list.push(consumer.downgrade())
    }
}

struct Options {
    rect: Rect,
    size: Option<(u32, u32)>,
    sampling: Sampling,
    samples: u8,
    mirror: i32,
    live: bool,
}
fn options(o: &Obj, r: Rect) -> Options {
    let l = o.is_class(&item::LAYER);
    let pick = |a, b| if l { a } else { b };
    let size = match o.get(pick(layer::TEXTURE_SIZE, source::SIZE)) {
        Value::IntSize(s) if !s.is_empty() => Some((s.w as u32, s.h as u32)),
        _ => None,
    };
    let rect = match o.get(pick(layer::SOURCE_RECT, source::RECT)) {
        Value::Rect(s) if !s.is_empty() => *s,
        _ => r,
    };
    let mode = o.num(pick(layer::WRAP_MODE, source::WRAP)) as i32;
    let wrap = |n| if mode & n != 0 { Wrap::Repeat } else { Wrap::Clamp };
    let sampling = Sampling {
        smooth: o.flag(pick(layer::SMOOTH, base::SMOOTH)),
        mipmap: o.flag(pick(layer::MIPMAP, source::MIPMAP)),
        wrap_x: wrap(1),
        wrap_y: wrap(2),
    };
    Options {
        rect,
        size,
        sampling,
        samples: o.num(pick(layer::SAMPLES, source::SAMPLES)) as u8,
        mirror: o.num(pick(layer::TEXTURE_MIRRORING, source::MIRROR)) as i32,
        live: o.flag(pick(layer::LIVE, source::LIVE)),
    }
}

pub(crate) fn texture_id() -> TextureId {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    TextureId(NEXT.fetch_add(1, Ordering::Relaxed))
}
impl Capture {
    /// Its `last`, for one that isn't live as what is to stay as it is for as long as the list is there. That may not be one
    /// that others keep.
    fn given(&self, mut def: TextureDef, opt: &Options) -> TextureDef {
        if opt.live {
            return def;
        }
        if !self.own.replace(true) {
            def.list = Rc::new(DisplayList { cmds: vec![Cmd::List(def.list)] });
            *self.last.borrow_mut() = Some(def.clone());
        }
        def.revision |= TextureDef::FROZEN;
        def
    }
    fn define(&self, raw: Rc<DisplayList>, opt: &Options) -> TextureDef {
        self.define_into(raw, opt, None)
    }
    fn define_into(
        &self,
        raw: Rc<DisplayList>,
        opt: &Options,
        alternate: Option<&Cell<Option<TextureId>>>,
    ) -> TextureDef {
        let last = self.last.borrow().clone();
        if let Some(old) = &last
            && (!opt.live
                || (self.mirror.get() == opt.mirror
                    && old.source_rect == opt.rect
                    && old.size == opt.size
                    && old.samples == opt.samples
                    && old.mipmap == opt.sampling.mipmap
                    && self.raw.borrow().as_ref().is_some_and(|p| p.same_contents(&raw))))
        {
            return self.given(old.clone(), opt);
        }
        let id = match (&last, alternate) {
            (Some(old), Some(other)) => other.replace(Some(old.id)).unwrap_or_else(texture_id),
            (Some(old), None) => old.id,
            (None, _) => texture_id(),
        };
        let revision = last.map_or(1, |t| t.revision + 1);
        self.mirror.set(opt.mirror);
        self.own.set(opt.mirror != 2);
        *self.raw.borrow_mut() = Some(raw.clone());
        let list = if opt.mirror == 2 {
            raw
        } else {
            let r = opt.rect;
            let x = opt.mirror & 1 != 0;
            let y = opt.mirror & 2 == 0;
            let transform = Affine([
                if x { -1. } else { 1. },
                0.,
                0.,
                if y { -1. } else { 1. },
                if x { r.x + r.right() } else { 0. },
                if y { r.y + r.bottom() } else { 0. },
            ]);
            Rc::new(DisplayList { cmds: vec![Cmd::Save { transform, opacity: 1. }, Cmd::List(raw), Cmd::Restore] })
        };
        let def = TextureDef {
            id,
            revision,
            list,
            source_rect: opt.rect,
            size: opt.size,
            mipmap: opt.sampling.mipmap,
            samples: opt.samples,
        };
        *self.last.borrow_mut() = Some(def.clone());
        self.given(def, opt)
    }
    pub(crate) fn plane(&self, rect: Rect, list: Rc<DisplayList>) -> TextureDef {
        let options = Options { rect, size: None, sampling: Sampling::default(), mirror: 2, live: true, samples: 0 };
        self.define(list, &options)
    }
    pub(crate) fn cached(&self, rect: Rect, list: &mut DisplayList) {
        let def = self.plane(rect, Rc::new(std::mem::take(list)));
        draw_at(def, rect, Sampling::default(), list);
    }
    pub fn proxy(&self, o: &Obj, consumer: &Obj, list: &mut DisplayList) -> TextureSource {
        observe(o, consumer);
        let def = self.plane(item::local_rect(o), item::tree(o));
        let id = def.id;
        list.cmds.push(Cmd::from(def));
        TextureSource::Texture(id)
    }
}
fn draw(o: &Obj, def: TextureDef, sampling: Sampling, l: &mut DisplayList) {
    draw_at(def, item::local_rect(o), sampling, l)
}
fn draw_at(def: TextureDef, dst: Rect, sampling: Sampling, l: &mut DisplayList) {
    let id = def.id;
    l.cmds.push(Cmd::from(def));
    if !dst.is_empty() {
        l.cmds.push(Cmd::from(ImageCmd {
            source: TextureSource::Texture(id),
            src: Rect::default(),
            dst,
            radii: [0.; 4],
            sampling,
            tint: Color::WHITE,
        }))
    }
}

#[derive(Default)]
struct Source {
    texture: Capture,
    scheduled: Cell<bool>,
    hidden: RefCell<WeakObj>,
    layer_input: Cell<bool>,
    capturing: Cell<bool>,
    feedback: Cell<bool>,
    alternate: Cell<Option<TextureId>>,
    tick: RefCell<Option<crate::clock::Subscription>>,
}
impl Source {
    // A recursive sampler reads the preceding frame. Keep just its texture
    // name, since embedding its list here would retain the entire history.
    fn previous(&self, o: &Obj) -> Option<(TextureSource, Sampling)> {
        if !o.flag(source::RECURSIVE) {
            return None;
        }
        self.feedback.set(true);
        let id = self.texture.last.borrow().as_ref()?.id;
        Some((TextureSource::Texture(id), options(o, Rect::default()).sampling))
    }
    fn next_frame(&self, o: &Obj) {
        if self.tick.borrow().is_some() {
            return;
        }
        let weak = o.downgrade();
        let sub = crate::clock::subscribe_seen(o.engine(), move |_| {
            if let Some(o) = weak.upgrade() {
                o.state::<Source>().unwrap().tick.take();
                item::update(&o);
            }
        });
        *self.tick.borrow_mut() = Some(sub);
    }
    fn capture(&self, o: &Obj) -> Option<(TextureDef, Sampling)> {
        let src = o.obj(source::ITEM)?;
        if self.capturing.get() || src == *o {
            return None;
        }
        let mut opt = options(o, item::local_rect(&src));
        let scheduled = self.scheduled.take();
        let last = self.texture.last.borrow().clone();
        if opt.live {
            observe(&src, o)
        } else if !scheduled
            && !self.layer_input.get()
            && let Some(last) = last
        {
            return Some((self.texture.given(last, &opt), opt.sampling));
        }
        let asked = opt.live;
        opt.live |= scheduled;
        if scheduled {
            // Another program's window in it can look different with nothing here having changed.
            self.texture.raw.take();
        }
        // An effect samples the layer before the effect itself is applied.
        let layer = if self.layer_input.get() { Some(enabled(&src)?) } else { None };
        let texture = if let Some(layer) = &layer { &layer.state::<Layer>()?.texture } else { &self.texture };
        let def = if layer.is_some() {
            if scheduled {
                texture.raw.take();
            }
            texture.define(item::contents(&src), &opt)
        } else {
            self.capturing.set(true);
            // ShaderEffectSource captures the item itself. Its layer effect
            // is drawn alongside it in the parent, outside this capture.
            let raw = item::contents(&src);
            self.capturing.set(false);
            if self.feedback.get() && o.flag(source::LIVE) {
                self.next_frame(o);
            }
            texture.define_into(raw, &opt, self.feedback.get().then_some(&self.alternate))
        };
        if scheduled {
            let w = o.downgrade();
            o.engine().later(move || {
                if let Some(o) = w.upgrade() {
                    o.emit(source::UPDATED, &[])
                }
            })
        }
        opt.live = asked;
        Some((texture.given(def, &opt), opt.sampling))
    }
}
impl Native for Source {
    dux_engine::renew!();

    fn begin(&self, o: &Obj) {
        o.set_quiet(source::SIZE, Value::IntSize(dux_scene::Size::default()));
        item::set_visual(o, &Draw)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if !self.layer_input.get() && matches!(s, source::ITEM | source::HIDE) {
            if let Some(prev) = self.hidden.take().upgrade() {
                item::hide_drawing(&prev, false)
            }
            if o.flag(source::HIDE)
                && let Some(src) = o.obj(source::ITEM)
            {
                item::hide_drawing(&src, true);
                *self.hidden.borrow_mut() = src.downgrade()
            }
        }
        if matches!(s, source::ITEM | source::LIVE | source::RECURSIVE) {
            self.tick.take();
            self.feedback.set(false);
        }
        if s == source::ITEM {
            self.texture.last.take();
            self.texture.raw.take();
        }
        if s == source::FORMAT && o.num(s) != 1. {
            o.warn("only RGBA8 textures are supported")
        }
        if s >= source::WRAP {
            item::update(o)
        }
    }
    fn leaving(&self, _: &Obj) {
        self.tick.take();
        if let Some(prev) = self.hidden.take().upgrade() {
            item::hide_drawing(&prev, false)
        }
    }
}
struct Draw;
impl Visual for Draw {
    fn paint(&self, o: &Obj, l: &mut DisplayList) {
        if let Some((def, s)) = o.state::<Source>().unwrap().capture(o) {
            draw(o, def, s, l)
        }
    }
}

#[derive(Default)]
pub(crate) struct Layer {
    texture: Capture,
    effect: RefCell<Option<Effect>>,
    building: Cell<bool>,
}
#[derive(Clone)]
struct Effect {
    root: Obj,
    input: Obj,
}
fn sync_input(l: &Obj, input: &Obj) {
    for (from, to) in [
        (layer::TEXTURE_SIZE, source::SIZE),
        (layer::SOURCE_RECT, source::RECT),
        (layer::SMOOTH, base::SMOOTH),
        (layer::MIPMAP, source::MIPMAP),
        (layer::LIVE, source::LIVE),
        (layer::WRAP_MODE, source::WRAP),
        (layer::FORMAT, source::FORMAT),
        (layer::TEXTURE_MIRRORING, source::MIRROR),
        (layer::SAMPLES, source::SAMPLES),
    ] {
        input.set(to, l.get(from));
    }
}
pub(crate) fn enabled(o: &Obj) -> Option<Obj> {
    if !o.has_group(base::LAYER) {
        return None;
    }
    o.obj(base::LAYER).filter(|l| l.flag(layer::ENABLED))
}
pub(crate) fn layer_input(shader: &Obj, name: &str) -> Option<Obj> {
    let parent = shader.parent()?;
    let effect = parent.state::<Layer>()?.effect.borrow();
    let effect = effect.as_ref()?;
    (&effect.root == shader && parent.string(layer::SAMPLER_NAME).as_ref() == name).then(|| effect.input.clone())
}

fn create_effect(o: &Obj, l: &Obj, c: &Obj) -> Result<Effect, Error> {
    let recipe = dux_engine::builtin::recipe(c)?;
    let mut making = Making::start(o.engine(), &recipe, Some(l), None, None)?;
    let root = making.root();
    if !item::is_item(root) {
        return Err(Error::new("layer.effect must create an Item"));
    }
    let input = Obj::of(o.engine(), &SOURCE);
    input.state::<Source>().unwrap().layer_input.set(true);
    input.set_parent(Some(l));
    input.set(source::ITEM, Value::Object(o.clone()));
    input.set(source::HIDE, true);
    sync_input(l, &input);
    if let Some(s) = root.ty().slot(Atom::new(&l.string(layer::SAMPLER_NAME))) {
        making.init(s, Value::Object(input.clone()))?
    }
    let effect = making.finish()?;
    let weak = o.downgrade();
    item::set_root(&effect, move || {
        if let Some(o) = weak.upgrade() {
            item::restack(&o)
        }
    });
    let effect = Effect { root: effect, input };
    effect.resize(o);
    // Bindings in the effect can change the layer during completion or sizing,
    // before Layer::changed can see this input.
    sync_input(l, &effect.input);
    Ok(effect)
}
impl Effect {
    fn resize(&self, o: &Obj) {
        for item in [&self.root, &self.input] {
            item::set_size(item, o.num(base::WIDTH), o.num(base::HEIGHT))
        }
    }
}
pub(crate) fn complete(o: &Obj) {
    let Some(l) = enabled(o) else { return };
    let state = l.state::<Layer>().unwrap();
    if let Some(c) = l.obj(layer::EFFECT)
        && !state.building.replace(true)
    {
        match create_effect(o, &l, &c) {
            Ok(e) => *state.effect.borrow_mut() = Some(e),
            Err(e) => o.warn(&e.to_string()),
        }
        state.building.set(false)
    }
}
pub(crate) fn resize(o: &Obj) {
    if let Some(l) = enabled(o) {
        let e = l.state::<Layer>().unwrap().effect.borrow().clone();
        if let Some(e) = e {
            e.resize(o)
        }
    }
}
impl Native for Layer {
    fn changed(&self, l: &Obj, s: Slot, _: &Value) {
        let Some(o) = l.parent() else { return };
        if matches!(s, layer::ENABLED | layer::EFFECT | layer::SAMPLER_NAME) {
            if let Some(e) = self.effect.take() {
                e.root.destroy();
                e.input.destroy()
            }
            if s == layer::ENABLED && !l.flag(s) {
                self.texture.last.take();
                self.texture.raw.take();
            }
            if o.is_complete() {
                complete(&o)
            }
        } else {
            let effect = self.effect.borrow().clone();
            if let Some(e) = effect {
                sync_input(l, &e.input);
            }
        }
        if s == layer::FORMAT && l.num(s) != 1. {
            o.warn("only RGBA8 textures are supported")
        }
        item::restack(&o)
    }
}
// Only a single, uniform opaque fill is independent of layer filtering,
// clipping and the order in which children blend.
fn solid(list: &DisplayList, bounds: Rect) -> bool {
    match list.cmds.as_slice() {
        [Cmd::List(l)] => solid(l, bounds),
        [Cmd::Rect(r)] => {
            r.rect == bounds
                && r.border == 0.
                && r.radii == [0.; 4]
                && !r.antialias
                && matches!(r.fill,Paint::Solid(c) if c.a == 1. && [c.r,c.g,c.b].iter().all(|v| (v*255.).fract()==0.))
        }
        _ => false,
    }
}

pub(crate) fn layer_tree(o: &Obj, l: &Obj, raw: Rc<DisplayList>) -> Rc<DisplayList> {
    let state = l.state::<Layer>().unwrap();
    let bounds = item::local_rect(o);
    let opt = options(l, bounds);
    let def = state.texture.define(raw, &opt);
    let effect = state.effect.borrow().clone();
    if let Some(e) = effect {
        return item::tree(&e.root);
    }
    // A sampler still needs the definition, even when displaying the
    // layer itself requires no intermediate texture. Use the captured
    // list so that a frozen layer keeps its previous contents.
    if def.list.cmds.is_empty() {
        return def.list;
    }
    if def.source_rect == bounds && def.size.is_none() && solid(&def.list, bounds) {
        let scale = image::scale(o);
        if (bounds.w * scale).fract() == 0. && (bounds.h * scale).fract() == 0. {
            return def.list;
        }
    }
    let mut list = DisplayList::default();
    draw(o, def, opt.sampling, &mut list);
    Rc::new(list)
}
pub fn sample(o: &Obj, consumer: &Obj, l: &mut DisplayList) -> Option<(TextureSource, Sampling)> {
    if !item::is_item(o) || o == consumer {
        return None;
    }
    observe(o, consumer);
    let (def, sampling) = if let Some(layer) = enabled(o) {
        let opt = options(&layer, item::local_rect(o));
        (layer.state::<Layer>()?.texture.define(item::contents(o), &opt), opt.sampling)
    } else if let Some(s) = o.state::<Source>() {
        if s.capturing.get() {
            return s.previous(o);
        }
        s.capture(o)?
    } else if o.is_class(&crate::canvas::CANVAS) {
        let pixels = crate::canvas::texture(o)?;
        let sampling = Sampling { smooth: o.flag(base::SMOOTH), ..Default::default() };
        return Some((TextureSource::Pixels(pixels), sampling));
    } else {
        return image::texture(o);
    };
    let id = def.id;
    l.cmds.push(Cmd::from(def));
    Some((TextureSource::Texture(id), sampling))
}
pub fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("ShaderEffectSource", &SOURCE)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{fixture::create, rectangle::rect};

    fn revision(o: &Obj) -> u64 {
        let l = item::tree(o);
        let Cmd::Texture(d) = &l.cmds[0] else { panic!("{l:?}") };
        d.revision
    }

    #[test]
    fn hidden_canvas_sampler() {
        let o = create(
            r#"import QtQuick
Item {
    Canvas {
        width: 2; height: 1; visible: false; smooth: false
        onPaint: {
            let c = getContext("2d")
            c.fillStyle = "red"
            c.fillRect(0,0,1,1)
        }
    }
}"#,
        );
        o.engine().poll();
        let canvas = item::children(&o).remove(0);
        let (TextureSource::Pixels(p), sampling) = sample(&canvas, &o, &mut DisplayList::default()).unwrap() else {
            panic!()
        };
        assert_eq!(p.rgba[..], [255, 0, 0, 255, 0, 0, 0, 0]);
        assert!(!sampling.smooth);
    }

    #[test]
    fn empty_and_solid_layers_only_need_a_texture_when_sampled() {
        let o = create("import QtQuick\nRectangle{width:24;height:12;layer.enabled:true;color:'transparent'}");
        assert!(item::tree(&o).cmds.is_empty());
        o.set(rect::COLOR, Value::Color(Color::WHITE));
        assert!(solid(&item::tree(&o), item::local_rect(&o)));
        let consumer = Obj::of(o.engine(), &ITEM);
        let mut list = DisplayList::default();
        assert!(matches!(sample(&o, &consumer, &mut list), Some((TextureSource::Texture(_), _))));
        assert!(matches!(&list.cmds[..], [Cmd::Texture(_)]));
        o.obj(base::LAYER).unwrap().set(layer::LIVE, false);
        o.set(rect::COLOR, Value::Color(Color::TRANSPARENT));
        assert!(solid(&item::tree(&o), item::local_rect(&o)));
        consumer.destroy();
    }

    #[test]
    fn repainting_an_identical_path_keeps_the_texture() {
        let a = Rc::new(DisplayList {
            cmds: vec![Cmd::from(dux_scene::PathCmd {
                path: Rc::default(),
                fill: None,
                stroke: None,
                antialias: true,
            })],
        });
        let mut b = (*a).clone();
        assert!(a.same_contents(&Rc::new(b.clone())));
        let Cmd::Path(p) = &mut b.cmds[0] else { unreachable!() };
        p.antialias = false;
        assert!(!a.same_contents(&Rc::new(b)));
    }

    #[test]
    fn layer_revision_tracks_content() {
        let o = create("import QtQuick\nRectangle{width:24;height:12;radius:2;layer.enabled:true}");
        let first = revision(&o);
        o.set(base::X, 10.);
        o.set(base::OPACITY, 0.3);
        assert_eq!(first, revision(&o));
        o.set(rect::COLOR, Value::Color(Color::BLACK));
        assert_eq!(first + 1, revision(&o));
        o.obj(base::LAYER).unwrap().set(layer::LIVE, false);
        o.set(rect::COLOR, Value::Color(Color::WHITE));
        // What goes on by itself in it stands still as well.
        assert_eq!((first + 1) | TextureDef::FROZEN, revision(&o));
    }
    #[test]
    fn an_update_that_was_asked_for_takes_a_new_picture() {
        let o = create(
            "import QtQuick
            Item {
                Rectangle { id: shown; width: 9; height: 9 }
                ShaderEffectSource { sourceItem: shown; width: 9; height: 9; live: false }
            }",
        );
        let grab = item::children(&o)[1].clone();
        let first = revision(&grab);
        item::update(&grab);
        assert_eq!(revision(&grab), first);
        // Another program draws in it, which nothing here hears of.
        grab.engine().invoke(&grab, "scheduleUpdate", &[]).unwrap().unwrap();
        assert!(revision(&grab) > first);

        // The same for what the effect of a layer gets.
        let o = create(
            "import QtQuick\nRectangle { width: 9; height: 9; layer { enabled: true; live: false; effect: Item {} } }",
        );
        let input =
            o.obj(base::LAYER).unwrap().state::<Layer>().unwrap().effect.borrow().as_ref().unwrap().input.clone();
        let revision = || input.state::<Source>().unwrap().capture(&input).unwrap().0.revision & !TextureDef::FROZEN;
        let first = revision();
        assert_eq!(revision(), first);
        input.engine().invoke(&input, "scheduleUpdate", &[]).unwrap().unwrap();
        assert!(revision() > first);
    }
    /// It says how long a picture is wanted that can't be drawn again.
    #[test]
    fn what_stays_as_it_is_has_a_list_of_its_own() {
        let o = create(
            "import QtQuick
            Item {
                Rectangle { id: shown; width: 9; height: 9; layer { enabled: true; live: false } }
                ShaderEffectSource { sourceItem: shown; width: 9; height: 9; live: false }
                ShaderEffectSource { sourceItem: shown; width: 9; height: 9 }
            }",
        );
        let list = |o: &Obj| o.state::<Source>().unwrap().capture(o).unwrap().0.list;
        let items = item::children(&o);
        let [_, frozen, goes_on] = &items[..] else { panic!() };
        let (first, second) = (Rc::downgrade(&list(frozen)), Rc::downgrade(&list(goes_on)));
        assert!(Rc::ptr_eq(&list(frozen), &first.upgrade().unwrap()));
        goes_on.set(source::LIVE, false);
        let second = [second, Rc::downgrade(&list(goes_on))];
        assert!(second[0].upgrade().is_some(), "the item has it");
        assert!(!second[1].ptr_eq(&second[0]) && !second[1].ptr_eq(&first));
        frozen.destroy();
        goes_on.destroy();
        drop(items);
        assert!(first.upgrade().is_none() && second[1].upgrade().is_none());
    }
    #[test]
    fn hidden_source_captures_visible_descendants() {
        let o = create(
            "import QtQuick
            Item {
                Item {id: group; width:30; height:40; visible:false
                    Rectangle {width:20; height:30}
                }
                ShaderEffectSource {sourceItem: group; textureSize:Qt.size(60,80); hideSource:true}
            }",
        );
        let children = item::children(&o);
        let (group, grab) = (&children[0], &children[1]);
        let capture = || {
            let tree = item::tree(grab);
            let Cmd::Texture(def) = &tree.cmds[0] else { panic!() };
            def.clone()
        };
        let def = capture();
        assert_eq!(def.size, Some((60, 80)));
        assert!(!def.list.cmds.is_empty());
        item::children(group)[0].set(base::VISIBLE, false);
        assert!(capture().list.cmds.is_empty());
        group.set(base::VISIBLE, true);
        assert_eq!(item::tree(&o).cmds.len(), 1);
        grab.set(source::HIDE, false);
        item::children(group)[0].set(base::VISIBLE, true);
        assert_eq!(item::tree(&o).cmds.len(), 2);
        grab.set(source::HIDE, true);
        grab.destroy();
        assert_eq!(item::state(group).hidden.get(), 0);
    }
    #[test]
    fn frozen_source_updates_once_when_scheduled() {
        let grab = create(
            "import QtQuick
            ShaderEffectSource {live:false; sourceItem:Rectangle{width:24;height:12}}",
        );
        let capture = || grab.state::<Source>().unwrap().capture(&grab).unwrap().0;
        let done = Rc::new(Cell::new(0));
        let n = done.clone();
        grab.on(source::UPDATED, move |_, _| n.set(n.get() + 1));
        let first = capture();
        grab.obj(source::ITEM).unwrap().set(rect::COLOR, Value::Color(Color::BLACK));
        assert_eq!(first.revision, capture().revision);
        let Some(dux_engine::Member::Method(m)) = grab.ty().member(Atom::new("scheduleUpdate")) else { panic!() };
        grab.call_method(m, &[]).unwrap();
        grab.call_method(m, &[]).unwrap();
        let second = capture();
        assert_eq!(first.id, second.id);
        assert_eq!(first.revision + 1, second.revision);
        assert_eq!(done.get(), 0);
        grab.engine().poll();
        assert_eq!(done.get(), 1);
    }
    #[test]
    fn nested_layer_reuses_the_same_revision() {
        let o = create(
            "import QtQuick
            Item {width:40;height:50;layer.enabled:true;Rectangle{width:40;height:50;layer.enabled:true}}",
        );
        let first = revision(&o);
        item::restack(&o);
        assert_eq!(first, revision(&o));
        item::children(&o)[0].set(rect::COLOR, Value::Color(Color::BLACK));
        assert_eq!(first + 1, revision(&o));
    }
    #[test]
    fn recursive_sampler_alternates_two_targets() {
        let grab = create(
            "import QtQuick
            ShaderEffectSource {
                id: grab; recursive:true; width:24; height:12
                sourceItem:ShaderEffect {visible:false;width:24;height:12;property var source: grab}
            }",
        );
        let shader = grab.obj(source::ITEM).unwrap();
        for _ in 0..30_000 {
            grab.engine().poll();
            if shader.num(crate::shader::shader::STATUS) == 0. {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let mut ids = Vec::new();
        let start = std::time::Instant::now();
        for i in 0..4 {
            let tree = item::tree(&grab);
            let Cmd::Texture(def) = &tree.cmds[0] else { panic!() };
            let inner = &def.list;
            let [Cmd::Shader(cmd)] = inner.cmds.as_slice() else { panic!() };
            if let Some(prev) = ids.last() {
                assert_ne!(def.id, *prev);
                assert!(matches!(cmd.textures[0].0,TextureSource::Texture(id) if id==*prev));
            }
            ids.push(def.id);
            crate::clock::tick(grab.engine(), start + std::time::Duration::from_millis(16 * (i + 1)));
        }
        assert_eq!(&ids[0..2], &ids[2..]);
        grab.set(source::LIVE, false);
        item::tree(&grab);
        assert!(!crate::clock::active(grab.engine()));
    }

    #[test]
    fn snapshot_excludes_the_sources_own_layer_effect() {
        // Qt 6.12.1 draws a blurred rectangle on screen and sharp edges
        // in a neighbouring frozen ShaderEffectSource of the same item.
        let grab = create(
            "import QtQuick
            import QtQuick.Effects
            ShaderEffectSource {
                width:160; height:120; live:false
                sourceItem: Item {
                    width:160; height:120; layer.enabled:true
                    layer.effect: MultiEffect { blurEnabled:true; blur:1; blurMax:48; autoPaddingEnabled:false }
                    Rectangle { anchors.centerIn:parent; width:70; height:80; color:'blue' }
                }
            }",
        );
        let src = grab.obj(source::ITEM).unwrap();
        assert!(item::tree(&src).cmds.iter().any(|c| matches!(c, Cmd::Effect(_))));
        let list = item::tree(&grab);
        let Cmd::Texture(def) = &list.cmds[0] else { panic!() };
        let [Cmd::List(shown)] = &def.list.cmds[..] else { panic!() };
        assert!(shown.same_contents(&item::contents(&src)));
    }

    #[test]
    fn effect_can_set_the_layer_crop_while_it_is_created() {
        let o = create(
            r#"import QtQuick
            Rectangle {
                id: box
                width: 80; height: 20
                layer.sourceRect: Qt.rect(0, 0, 60, 20)
                layer.enabled: true
                layer.effect: Item {
                    property Item source
                    Binding { target: box.layer; property: "sourceRect"; value: Qt.rect(0, 0, box.width, box.height) }
                    Binding { target: box.layer; property: "smooth"; value: true }
                }
            }"#,
        );
        let layer = enabled(&o).unwrap();
        let effect = layer.state::<Layer>().unwrap().effect.borrow().clone().unwrap();
        let bounds = item::local_rect(&o);
        assert_eq!(options(&layer, bounds).rect, bounds);
        let sample = options(&effect.input, bounds);
        assert_eq!(sample.rect, bounds);
        assert!(sample.sampling.smooth);
    }

    #[test]
    fn effect_wraps_layer() {
        let o = create(
            "import QtQuick\nimport QtQuick.Effects\nRectangle{width:24;height:12;layer.enabled:true;layer.effect: MultiEffect {blurEnabled:true;blur:0.5}}",
        );
        let list = item::tree(&o);
        let l = &list;
        assert!(l.cmds.iter().any(|c| matches!(c,Cmd::Effect(e) if e.blur==16.)));
        o.set(rect::COLOR, Value::Color(Color::BLACK));
        assert!(!Rc::ptr_eq(&list, &item::tree(&o)));
    }
}
