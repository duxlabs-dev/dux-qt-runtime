//! Canvas retains its drawing between paint events. The context records scene commands.
mod raster;
use crate::{
    composite, host, image,
    item::{self, ITEM, Visual},
    path,
    svgpath::{Builder, Element},
};
use dux_engine::{Engine, Error, Native, Obj, Slot, Value, class, coerce::number as num};
use dux_scene::{
    Affine, Cap, Clip, Cmd, Color, DisplayList, FillRule, FontSpec, ImageCmd, Join, Paint, Path, PathCmd, PathEl,
    Pixels, Point, Rect, RectCmd, Size, Spread, Stops, Stroke, TextureSource, Wrap,
};
use item::item as base;
use raster::{Op, Raster, Shadow, blend};
use resvg::tiny_skia::BlendMode;
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
type R = Result<Value, Error>;
class! {
    pub CANVAS "Canvas":ITEM,mod canvas{
        state: |_|Rc::new(Canvas::default());
        props{
            AVAILABLE "available":Ty::Bool,flag::READONLY;
            TYPE "contextType":Ty::String;
            CONTEXT "context":Ty::Var,flag::READONLY;
            SIZE "canvasSize":Ty::Size;
            TILE "tileSize":Ty::IntSize;
            WINDOW "canvasWindow":Ty::Rect;
            TARGET "renderTarget":Ty::Enum("RenderTarget");
            STRATEGY "renderStrategy":Ty::Enum("RenderStrategy");
        }
        signals{ PAINT "paint"("region"); PAINTED "painted"; LOADED "imageLoaded"; }
        methods{
            "getContext"=>context;
            "toDataURL"=>raster::data_url;
            "save"=>raster::save_file;
            "requestPaint"=>|o,_|{request(o,window(o));Ok(Value::Undefined)};
            "markDirty"=>|o,a|{if let Some(Value::Rect(r))=a.first(){request(o,**r)}Ok(Value::Undefined)};
            "loadImage"=>load;
            "unloadImage"=>unload;
            "isImageLoading"=>|o,a|status(o,a,2.);
            "isImageLoaded"=>|o,a|status(o,a,1.);
            "isImageError"=>|o,a|status(o,a,3.);
            "requestAnimationFrame"=>frame;
            "cancelRequestAnimationFrame"=>|o,a|{o.state::<Canvas>().unwrap().frames.borrow_mut().remove(&(num(a,0) as u64));Ok(Value::Undefined)};
        }
        enums{"RenderTarget"{Image=0,FramebufferObject=1} "RenderStrategy"{Immediate=0,Threaded=1,Cooperative=2}}
    }
}
#[derive(Default)]
struct Canvas {
    frames: RefCell<HashMap<u64, crate::clock::Subscription>>,
    explicit: Cell<u8>,
    region: Cell<Option<Rect>>,
    images: RefCell<HashMap<String, Obj>>,
}
impl Canvas {
    fn dimensions(&self, o: &Obj) {
        let r = item::local_rect(o);
        let size = Size::new(r.w, r.h);
        // They start as one pixel, and an item without a size leaves that.
        if size == Size::default() && o.get(canvas::TILE).as_size() == Some(Size::new(1.0, 1.0)) {
            return;
        }
        for (i, s) in [canvas::SIZE, canvas::TILE, canvas::WINDOW].into_iter().enumerate() {
            let v = if s == canvas::WINDOW {
                Value::rect(r)
            } else if s == canvas::TILE {
                Value::IntSize(Size::new(size.w.round(), size.h.round()))
            } else {
                Value::Size(size)
            };
            if self.explicit.get() & (1 << i) == 0 && !o.get(s).same(&v) {
                o.set_quiet(s, v);
                o.announce(s)
            }
        }
    }
}
impl Native for Canvas {
    fn begin(&self, o: &Obj) {
        o.set_quiet(canvas::SIZE, Value::Size(Size::new(1.0, 1.0)));
        o.set_quiet(canvas::TILE, Value::IntSize(Size::new(1.0, 1.0)));
        item::set_visual(o, &Draw)
    }
    fn complete(&self, o: &Obj) {
        self.dimensions(o);
        request(o, window(o))
    }
    fn filter(&self, _: &Obj, s: Slot, v: Value) -> Option<Value> {
        if (canvas::SIZE..=canvas::WINDOW).contains(&s) {
            self.explicit.set(self.explicit.get() | 1 << (s - canvas::SIZE))
        }
        Some(v)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if matches!(s, base::WIDTH | base::HEIGHT | canvas::SIZE)
            && let Some(ctx) = o.obj(canvas::CONTEXT)
        {
            state(&ctx).area.take();
        }
        if o.is_complete() && matches!(s, base::WIDTH | base::HEIGHT | canvas::WINDOW | canvas::SIZE | canvas::TYPE) {
            self.dimensions(o);
            request(o, window(o))
        }
    }
    fn leaving(&self, _: &Obj) {
        self.frames.borrow_mut().clear()
    }
}
fn window(o: &Obj) -> Rect {
    if let Value::Rect(r) = o.get(canvas::WINDOW) { *r } else { item::local_rect(o) }
}
fn area(o: &Obj) -> Rect {
    if let Value::Size(s) = o.get(canvas::SIZE) { Rect::new(0., 0., s.w, s.h) } else { item::local_rect(o) }
}
fn request(o: &Obj, r: Rect) {
    let state = o.state::<Canvas>().unwrap();
    let queued = state.region.get();
    state.region.set(Some(queued.map_or(r, |prev| prev.union(r))));
    if queued.is_some() {
        return;
    }
    let weak = o.downgrade();
    o.engine().later(move || {
        let Some(o) = weak.upgrade() else { return };
        let r = o.state::<Canvas>().unwrap().region.take().unwrap_or_default();
        o.set(canvas::AVAILABLE, true);
        if o.string(canvas::TYPE).as_ref() == "2d" {
            let _ = context(&o, &[Value::str("2d")]);
        }
        if r.is_empty() {
            return;
        }
        let drawing = |o: &Obj, f: &dyn Fn(&Context)| {
            if let Some(ctx) = o.obj(canvas::CONTEXT) {
                f(ctx.state().unwrap())
            }
        };
        drawing(&o, &|s| {
            s.turn_over();
            s.busy.set(true)
        });
        o.emit(canvas::PAINT, &[Value::rect(r)]);
        drawing(&o, &|s| {
            s.busy.set(false);
            s.painted(&o)
        });
        item::update(&o);
        o.emit(canvas::PAINTED, &[])
    })
}
fn context(o: &Obj, a: &[Value]) -> R {
    if a.first().is_none_or(|v| v.text().as_ref() != "2d") {
        return Ok(Value::Null);
    }
    if let Some(ctx) = o.obj(canvas::CONTEXT) {
        return Ok(Value::Object(ctx));
    }
    let ctx = Obj::of(o.engine(), &CONTEXT);
    ctx.set_parent(Some(o));
    o.set(canvas::CONTEXT, Value::Object(ctx.clone()));
    Ok(Value::Object(ctx))
}
struct Epoch(std::time::Instant);
fn frame(o: &Obj, a: &[Value]) -> R {
    let weak = o.downgrade();
    let callback = a.first().cloned().unwrap_or_default();
    let id = o.engine().next_id();
    let sub = crate::clock::subscribe_seen(o.engine(), move |now| {
        if let Some(o) = weak.upgrade() {
            o.state::<Canvas>().unwrap().frames.borrow_mut().remove(&id);
            let epoch = o.engine().provided_or(|| Epoch(now));
            let ms = now.saturating_duration_since(epoch.0).as_secs_f64() * 1000.;
            o.engine().run(&callback, &Value::Object(o.clone()), &[ms.into()]);
        }
    });
    o.state::<Canvas>().unwrap().frames.borrow_mut().insert(id, sub);
    Ok(Value::Number(id as f64))
}
fn key(a: &[Value]) -> String {
    a.first().map_or_else(String::new, |v| v.text().to_string())
}
fn load(o: &Obj, a: &[Value]) -> R {
    let name = key(a);
    let all = &o.state::<Canvas>().unwrap().images;
    if all.borrow().contains_key(&name) {
        return Ok(Value::Undefined);
    }
    let i = Obj::of(o.engine(), &image::IMAGE);
    i.set_parent(Some(o));
    image::set_unscaled(&i);
    i.on(item::changed(image::image_base::STATUS), |i, _| {
        if i.num(image::image_base::STATUS) != 2.
            && let Some(o) = i.parent()
        {
            o.emit(canvas::LOADED, &[])
        }
    });
    all.borrow_mut().insert(name.clone(), i.clone());
    if let Some(s) = a.get(1).and_then(Value::as_size) {
        i.set(image::image::SIZE, Value::IntSize(s))
    }
    i.set(image::image_base::SOURCE, Value::Url(image::resolve(o, &name).into()));
    Ok(Value::Undefined)
}
fn unload(o: &Obj, a: &[Value]) -> R {
    let i = o.state::<Canvas>().unwrap().images.borrow_mut().remove(&key(a));
    if let Some(i) = i {
        i.destroy()
    }
    Ok(Value::Undefined)
}
fn status(o: &Obj, a: &[Value], status: f64) -> R {
    let i = o.state::<Canvas>().unwrap().images.borrow().get(&key(a)).cloned();
    Ok(Value::Bool(i.is_some_and(|i| i.num(image::image_base::STATUS) == status)))
}
// Shader samplers read the canvas backing store, including when the item is hidden.
pub(crate) fn texture(o: &Obj) -> Option<Rc<Pixels>> {
    let ctx = o.obj(canvas::CONTEXT)?;
    state(&ctx).pixels(o).map_err(|e| o.warn(&e.to_string())).ok()
}
pub(crate) fn rescaled(o: &Obj) {
    if o.is_class(&CANVAS) {
        item::update(o)
    }
}
struct Draw;
impl Visual for Draw {
    fn paint(&self, o: &Obj, l: &mut DisplayList) {
        let Some(ctx) = o.obj(canvas::CONTEXT) else { return };
        let list = match state(&ctx).display(o) {
            Ok(v) => v,
            Err(e) => {
                o.warn(&e.to_string());
                return;
            }
        };
        if list.is_empty() {
            return;
        }
        let r = item::local_rect(o);
        let Value::Rect(window) = o.get(canvas::WINDOW) else { return };
        if window.is_empty() {
            return;
        }
        let transform =
            Affine::scale(r.w / window.w, r.h / window.h).then_inner(Affine::translate(-window.x, -window.y));
        l.cmds.push(Cmd::PushClip(Clip { rect: r, radii: [0.; 4] }));
        l.cmds.push(Cmd::Save { transform, opacity: 1. });
        // Qt fades the picture, not each shape.
        l.cmds.push(Cmd::Group(Rc::new(DisplayList { cmds: list })));
        l.cmds.push(Cmd::Restore);
        l.cmds.push(Cmd::PopClip)
    }
}
class! {
    CONTEXT "Context2D",mod ctx{
        state: |_|Rc::new(Context::default());
        alone: true;
        props{
            FILL "fillStyle":Ty::Var=>Def::Str("#000000");
            STROKE "strokeStyle":Ty::Var=>Def::Str("#000000");
            ALPHA "globalAlpha":Ty::Real,flag::RESET=>Def::Num(1.);
            MODE "globalCompositeOperation":Ty::String=>Def::Str("source-over");
            WIDTH "lineWidth":Ty::Real,flag::RESET=>Def::Num(1.);
            JOIN "lineJoin":Ty::String=>Def::Str("miter");
            CAP "lineCap":Ty::String=>Def::Str("butt");
            LIMIT "miterLimit":Ty::Real,flag::RESET=>Def::Num(10.);
            OFFSET "lineDashOffset":Ty::Real,flag::RESET;
            DASH "lineDash":Ty::Array;
            FONT "font":Ty::String=>Def::Str("10px sans-serif");
            ALIGN "textAlign":Ty::String=>Def::Str("start");
            BASELINE "textBaseline":Ty::String=>Def::Str("alphabetic");
            RULE "fillRule":Ty::Int=>Def::Num(1.);
            SHADOW "shadowColor":Ty::Var=>Def::Str("#000000");
            BLUR "shadowBlur":Ty::Real,flag::RESET;
            DX "shadowOffsetX":Ty::Real,flag::RESET;
            DY "shadowOffsetY":Ty::Real,flag::RESET;
            PATH "path":Ty::String,flag::ALWAYS;
            CANVAS "canvas":Ty::Object("Canvas"),flag::READONLY|flag::COMPUTED;
        }
        methods{
            "createImageData"=>raster::create; "getImageData"=>raster::get; "putImageData"=>raster::put;
            "text"=>|o,a|text(o,a,None);
            "reset"=>reset; "save"=>save; "restore"=>restore;
            "beginPath"=>|o,_|{state(o).path.take();ok(o)};
            "closePath"=>|o,_|add(o,Element::Close);
            "moveTo"=>|o,a|finite(o,a,2,0,|a|add(o,Element::Move(pt(a,0))));
            "lineTo"=>|o,a|finite(o,a,2,0,|a|add(o,Element::Line(pt(a,0))));
            "quadraticCurveTo"=>|o,a|finite(o,a,4,0,|a|add(o,Element::Quad(pt(a,0),pt(a,2))));
            "bezierCurveTo"=>|o,a|finite(o,a,6,0,|a|add(o,Element::Cubic(pt(a,0),pt(a,2),pt(a,4))));
            "rect"=>|o,a|finite(o,a,4,0,|a|rectangle(o,a));
            "roundedRect"=>|o,a|finite(o,a,6,0,|a|rounded(o,a));
            "ellipse"=>|o,a|finite(o,a,4,0,|a|arc(o,a,true));
            "arc"=>|o,a|finite(o,a,5,2,|a|arc(o,a,false));
            "arcTo"=>|o,a|finite(o,a,5,4,|a|arc_to(o,a));
            "fill"=>|o,_|draw_path(o,false); "stroke"=>|o,_|draw_path(o,true);
            "clip"=>clip; "isPointInPath"=>hit;
            "fillRect"=>|o,a|finite(o,a,4,0,|a|draw_rect(o,a,0)); "strokeRect"=>|o,a|finite(o,a,4,0,|a|draw_rect(o,a,1)); "clearRect"=>|o,a|finite(o,a,4,0,|a|draw_rect(o,a,2));
            "translate"=>|o,a|finite(o,a,2,0,|a|transform(o,Affine::translate(num(a,0),num(a,1))));
            "scale"=>|o,a|finite(o,a,2,0,|a|transform(o,Affine::scale(num(a,0),num(a,1))));
            "rotate"=>|o,a|finite(o,a,1,0,|a|transform(o,Affine::rotate(num(a,0).to_degrees())));
            "shear"=>|o,a|finite(o,a,2,0,|a|transform(o,Affine([1.,num(a,1),num(a,0),1.,0.,0.])));
            // Qt has this one come after all before it, unlike the others.
            "transform"=>|o,a|finite(o,a,6,0,|a|{
                let all=&state(o).matrix;
                all.set(matrix(a).then_inner(all.get()));
                ok(o)
            });
            "setTransform"=>|o,a|finite(o,a,6,0,|a|{state(o).matrix.set(matrix(a));ok(o)});
            "resetTransform"=>|o,_|{state(o).matrix.set(Affine::IDENTITY);ok(o)};
            "createLinearGradient"=>|o,a|gradient(o,a,0);
            "createRadialGradient"=>|o,a|gradient(o,a,1);
            "createConicalGradient"=>|o,a|gradient(o,a,2);
            "createPattern"=>pattern; "drawImage"=>draw_image;
            "fillText"=>|o,a|text(o,a,Some(false)); "strokeText"=>|o,a|text(o,a,Some(true)); "measureText"=>measure;
            "setLineDash"=>dash;
            "getLineDash"=>|o,_|Ok(o.get(ctx::DASH));
        }
    }
}
#[derive(Default)]
struct Context {
    ops: RefCell<Vec<Op>>,
    /// What was drawn before `ops`, once as scripts read it and once as it is seen if that differs.
    base: RefCell<Vec<Raster>>,
    /// Those last asked for, with `base` in them.
    rasters: RefCell<Vec<Raster>>,
    /// Tells the operations of a paint from earlier ones.
    turn: Cell<u32>,
    /// Each paint draws much over the ones before, and clears nothing.
    grows: Cell<bool>,
    /// Operations looked at in this turn for whether something covers them.
    looks: Cell<usize>,
    path: RefCell<Path>,
    matrix: Cell<Affine>,
    clips: RefCell<Rc<Vec<PathCmd>>>,
    stack: RefCell<Vec<Saved>>,
    /// In a paint, which ends with an update.
    busy: Cell<bool>,
    /// Until one of its properties changes, as thousands of shapes can be drawn with the same.
    look: Cell<Option<Look>>,
    /// The same for `fillStyle`, if that is a colour.
    fill: Cell<Option<Color>>,
    /// The last names of colours that code gave.
    colors: RefCell<Vec<(Rc<str>, Color)>>,
    /// The canvas's in this turn.
    area: Cell<Option<Rect>>,
}
/// What the properties say of each shape, but its paint.
#[derive(Clone, Copy)]
struct Look {
    mode: BlendMode,
    alpha: f32,
    shadow: Option<Shadow>,
}
struct Saved {
    /// The properties that have changed since, as they were.
    style: Vec<(Slot, Value)>,
    matrix: Affine,
    clips: Rc<Vec<PathCmd>>,
}
impl Native for Context {
    fn filter(&self, _: &Obj, s: Slot, v: Value) -> Option<Value> {
        match s {
            ctx::ALPHA if !(0. ..=1.).contains(&v.number()) => None,
            ctx::WIDTH | ctx::LIMIT if v.number() <= 0. || !v.number().is_finite() => None,
            ctx::BLUR if v.number() <= 0. || !v.number().is_finite() => None,
            ctx::OFFSET | ctx::DX | ctx::DY if !v.number().is_finite() => None,
            ctx::MODE if blend(&v.text()).is_none() => None,
            ctx::JOIN if !matches!(&*v.text(), "round" | "miter" | "bevel") => None,
            ctx::CAP if !matches!(&*v.text(), "round" | "square" | "butt") => None,
            ctx::ALIGN if !matches!(&*v.text(), "left" | "right" | "start" | "end" | "center") => None,
            ctx::BASELINE
                if !matches!(&*v.text(), "top" | "bottom" | "middle" | "alphabetic" | "hanging" | "ideographic") =>
            {
                None
            }
            ctx::FILL | ctx::STROKE | ctx::SHADOW if v.as_object().is_none() => self.color(&v).map(Value::Color),
            _ => Some(v),
        }
    }

    fn take_text(&self, o: &Obj, s: Slot, text: &str) -> bool {
        if !matches!(s, ctx::FILL | ctx::STROKE) {
            return false;
        }
        let known = self.colors.borrow().iter().find(|(name, _)| **name == *text).map(|(_, c)| *c);
        // Anything else than a colour may have to be let go of.
        let (Some(new), old @ Value::Color(_)) = (known, o.get(s)) else { return false };
        let new = Value::Color(new);
        if !old.same(&new) {
            o.set_quiet(s, new);
            self.changed(o, s, &old);
        }
        true
    }

    fn reset(&self, _: &Obj, _: Slot) -> bool {
        // `undefined` is no number, and leaves them as they are.
        true
    }
    fn read(&self, o: &Obj, s: Slot) -> Value {
        if s == ctx::CANVAS { Value::object(o.parent()) } else { Value::Undefined }
    }
    fn changed(&self, o: &Obj, s: Slot, old: &Value) {
        if s < ctx::PATH
            && let Some(saved) = self.stack.borrow_mut().last_mut()
            && saved.style.iter().all(|(slot, _)| *slot != s)
        {
            saved.style.push((s, old.clone()));
        }
        self.forget(s);
        if s == ctx::PATH {
            match crate::svgpath::parse(&o.string(s)) {
                Ok(mut p) => {
                    path::map(&mut p, self.matrix.get());
                    *self.path.borrow_mut() = p
                }
                Err(e) => o.warn(&format!("invalid canvas path at {}", e.offset)),
            }
        }
    }
}
impl Context {
    /// Lets go of what was worked out from a property that has changed.
    fn forget(&self, s: Slot) {
        match s {
            ctx::ALPHA | ctx::MODE | ctx::SHADOW | ctx::BLUR | ctx::DX | ctx::DY => _ = self.look.take(),
            ctx::FILL => _ = self.fill.take(),
            _ => {}
        }
    }
    fn color(&self, v: &Value) -> Option<Color> {
        let Value::String(name) = v else { return color(v) };
        let mut known = self.colors.borrow_mut();
        if let Some((_, c)) = known.iter().find(|(n, _)| n == name) {
            return Some(*c);
        }
        let c = color(v)?;
        known.truncate(3);
        known.insert(0, (name.clone(), c));
        Some(c)
    }
    fn look(&self, o: &Obj) -> Look {
        self.look.get().unwrap_or_else(|| {
            let color = o.get(ctx::SHADOW).as_color().unwrap_or_default();
            let (offset, blur) = (Point::new(o.num(ctx::DX), o.num(ctx::DY)), o.num(ctx::BLUR));
            let look = Look {
                mode: blend(&o.string(ctx::MODE)).unwrap_or_default(),
                alpha: o.num(ctx::ALPHA).clamp(0., 1.) as f32,
                shadow: (color.a > 0. && (offset != Point::default() || blur > 0.)).then_some(Shadow {
                    color,
                    offset,
                    blur,
                }),
            };
            self.look.set(Some(look));
            look
        })
    }
}
fn state(o: &Obj) -> &Context {
    o.state().unwrap()
}
fn ok(o: &Obj) -> R {
    Ok(Value::Object(o.clone()))
}
/// The arguments with the `n` from `at` on as numbers. Each is converted in turn, which can run code, `first` before the
/// others.
fn numbers<'a>(o: &Obj, a: &'a [Value], at: usize, n: usize, first: usize) -> Result<Cow<'a, [Value]>, Error> {
    let all = at..at + n;
    if a[all.clone()].iter().all(|v| matches!(v, Value::Number(_))) {
        return Ok(a.into());
    }
    let (mut new, js) = (a.to_vec(), o.engine().js());
    for i in std::iter::once(first).chain(all.filter(|i| *i != first)) {
        new[i] = Value::Number(js.converted_number(&a[i])?)
    }
    Ok(new.into())
}
/// Calls `f` with the first `n` as numbers. Without all of them, or if one is not finite, a call does nothing.
#[inline(always)]
fn finite(o: &Obj, a: &[Value], n: usize, first: usize, f: impl Fn(&[Value]) -> R) -> R {
    let is_finite = |v: &Value| matches!(v, Value::Number(n) if n.is_finite());
    let Some(these) = a.get(..n) else { return ok(o) };
    if these.iter().all(is_finite) {
        return f(a);
    }
    let a = numbers(o, a, 0, n, first)?;
    if a[..n].iter().all(is_finite) { f(&a) } else { ok(o) }
}
fn pt(a: &[Value], i: usize) -> Point {
    Point::new(num(a, i), num(a, i + 1))
}
fn rect(a: &[Value]) -> Rect {
    Rect::new(num(a, 0), num(a, 1), num(a, 2), num(a, 3))
}
fn matrix(a: &[Value]) -> Affine {
    Affine(std::array::from_fn(|i| num(a, i)))
}
fn transform(o: &Obj, m: Affine) -> R {
    let t = &state(o).matrix;
    t.set(t.get().then_inner(m));
    ok(o)
}
fn reset(o: &Obj, _: &[Value]) -> R {
    let s = state(o);
    s.matrix.set(Affine::IDENTITY);
    s.stack.take();
    s.clear();
    s.path.take();
    s.clips.take();
    s.look.take();
    s.fill.take();
    for i in 0..ctx::PATH {
        o.set_quiet(i, dux_engine::types::initial_for(o, i, &o.ty().props[i]))
    }
    ok(o)
}
fn save(o: &Obj, _: &[Value]) -> R {
    let s = state(o);
    let saved = Saved { style: Vec::new(), matrix: s.matrix.get(), clips: s.clips.borrow().clone() };
    s.stack.borrow_mut().push(saved);
    ok(o)
}
fn restore(o: &Obj, _: &[Value]) -> R {
    let s = state(o);
    let saved = s.stack.borrow_mut().pop();
    if let Some(v) = saved {
        for (i, p) in v.style {
            o.set_quiet(i, p);
            s.forget(i);
        }
        s.matrix.set(v.matrix);
        *s.clips.borrow_mut() = v.clips;
    }
    ok(o)
}
fn current(p: &Path) -> Option<Point> {
    match *p.0.last()? {
        PathEl::Move(x) | PathEl::Line(x) | PathEl::Quad(_, x) | PathEl::Cubic(_, _, x) => Some(x),
        PathEl::Close => p.0.iter().rev().find_map(|e| if let PathEl::Move(x) = e { Some(*x) } else { None }),
    }
}
fn add(o: &Obj, el: Element<'_>) -> R {
    let s = state(o);
    let mut b = Builder::default();
    b.append(el, Default::default());
    path::map(&mut b.path, s.matrix.get());
    let mut p = s.path.borrow_mut();
    if p.0.is_empty() {
        let start = match b.path.0.first() {
            Some(PathEl::Line(x) | PathEl::Quad(x, _) | PathEl::Cubic(x, _, _)) => Some(*x),
            Some(PathEl::Close) => return ok(o),
            _ => None,
        };
        if let Some(x) = start {
            p.0.push(PathEl::Move(x))
        }
    }
    p.0.extend(b.path.0);
    ok(o)
}
fn rectangle(o: &Obj, a: &[Value]) -> R {
    add(o, Element::Rectangle { rect: rect(a), radii: [0.; 4], bevel: [false; 4] })
}
fn rounded(o: &Obj, a: &[Value]) -> R {
    let r = rect(a);
    let radii = Size::new(num(a, 4).min(r.w / 2.), num(a, 5).min(r.h / 2.));
    if radii.is_empty() {
        return rectangle(o, a);
    }
    let (left, top) = (r.x + radii.w, r.y + radii.h);
    let (right, bottom) = (r.x + r.w - radii.w, r.y + r.h - radii.h);
    for (x, y, start) in [(left, top, 180.), (right, top, 270.), (right, bottom, 0.), (left, bottom, 90.)] {
        let center = Point::new(x, y);
        add(o, Element::AngleArc { center, radii, start, sweep: 90., move_to_start: start == 180. })?;
    }
    add(o, Element::Close)
}
fn arc(o: &Obj, a: &[Value], ellipse: bool) -> R {
    let (center, radii, start, sweep) = if ellipse {
        let r = rect(a);
        (Point::new(r.x + r.w / 2., r.y + r.h / 2.), Size::new(r.w / 2., r.h / 2.), 0., 360.)
    } else {
        if num(a, 2) < 0. {
            return Err(Error::new("Incorrect argument radius"));
        }
        let start = num(a, 3).to_degrees();
        let delta = num(a, 4).to_degrees() - start;
        let reverse = a.get(5).is_some_and(Value::truthy);
        let sign = if reverse { -1. } else { 1. };
        let sweep = if delta * sign >= 360. { 360. * sign } else { (delta * sign).rem_euclid(360.) * sign };
        (pt(a, 0), Size::new(num(a, 2), num(a, 2)), start, sweep)
    };
    let move_to_start = ellipse || state(o).path.borrow().0.is_empty();
    add(o, Element::AngleArc { center, radii, start, sweep, move_to_start })
}
fn arc_to(o: &Obj, a: &[Value]) -> R {
    let (corner, next, r) = (pt(a, 0), pt(a, 2), num(a, 4));
    if r < 0. {
        return Err(Error::new("Incorrect argument radius"));
    }
    let s = state(o);
    let start = current(&s.path.borrow()).and_then(|p| s.matrix.get().inverse().map(|m| m.map(p)));
    let Some(start) = start else { return add(o, Element::Move(corner)) };
    let unit = |p: Point| {
        let (x, y) = (p.x - corner.x, p.y - corner.y);
        let d = x.hypot(y);
        Point::new(x / d, y / d)
    };
    let (u, v) = (unit(start), unit(next));
    let cross = u.x * v.y - u.y * v.x;
    if !cross.is_finite() || cross.abs() < 1e-10 || r <= 0. {
        return add(o, Element::Line(corner));
    }
    let d = r * (1. + u.x * v.x + u.y * v.y) / cross.abs();
    let tangent = |p: Point| Point::new(corner.x + p.x * d, corner.y + p.y * d);
    let p = tangent(u);
    let q = tangent(v);
    add(o, Element::Line(p))?;
    let center = Point::new(p.x - u.y * cross.signum() * r, p.y + u.x * cross.signum() * r);
    let angle = |p: Point| (p.y - center.y).atan2(p.x - center.x).to_degrees();
    add(
        o,
        Element::AngleArc {
            center,
            radii: Size::new(r, r),
            start: angle(p),
            sweep: (angle(q) - angle(p) + 180.).rem_euclid(360.) - 180.,
            move_to_start: false,
        },
    )
}
fn rule(o: &Obj) -> FillRule {
    if o.num(ctx::RULE) == 0. { FillRule::OddEven } else { FillRule::NonZero }
}
fn hit(o: &Obj, a: &[Value]) -> R {
    use kurbo::Shape;
    if a.len() < 2 {
        return Ok(Value::Bool(false));
    }
    let p = pt(&numbers(o, a, 0, 2, 0)?, 0);
    if !p.x.is_finite() || !p.y.is_finite() {
        return Ok(Value::Bool(false));
    }
    let n = path::bez(&state(o).path.borrow()).winding(kurbo::Point::new(p.x, p.y));
    Ok(Value::Bool(if rule(o) == FillRule::OddEven { n % 2 != 0 } else { n != 0 }))
}
fn clip(o: &Obj, _: &[Value]) -> R {
    let s = state(o);
    let mask = PathCmd {
        path: Rc::new(s.path.borrow().clone()),
        fill: Some((Paint::Solid(Color::WHITE), rule(o))),
        stroke: None,
        antialias: true,
    };
    let mut clips = s.clips.borrow_mut();
    // Clipping to the same path in each paint changes nothing, but would add up.
    if !clips.iter().any(|c| raster::same_clip(c, &mask)) {
        Rc::make_mut(&mut clips).push(mask);
    }
    drop(clips);
    ok(o)
}
fn emit(o: &Obj, mut command: Cmd, transform: Affine, clear: bool) -> R {
    let Some(canvas) = o.parent() else { return ok(o) };
    let s = state(o);
    let Look { mut mode, mut alpha, mut shadow } = s.look(o);
    if clear {
        (mode, shadow) = (BlendMode::Clear, None);
    }
    if mode == BlendMode::Clear {
        alpha = 1.;
        if !clear {
            command = raster::clearing(command);
        }
    }
    let (clips, turn) = (s.clips.borrow().clone(), s.turn.get());
    let op =
        Op { command, transform, alpha, mode, clips, shadow, reach: Rect::default(), turn, blank: 0, near: Vec::new() };
    let Some(op) = op.measure() else { return ok(o) };
    if !s.cover(&op, &canvas) {
        s.ops.borrow_mut().push(op);
        let count = s.ops.borrow().len();
        if count >= 16 && count.is_power_of_two() {
            s.painting(&canvas);
        }
    }
    if !s.busy.get() {
        item::update(&canvas);
    }
    ok(o)
}
fn dash(o: &Obj, a: &[Value]) -> R {
    let old = o.get(ctx::DASH);
    o.write(ctx::DASH, a.first().cloned().unwrap_or_default())?;
    let Value::Array(d) = o.get(ctx::DASH) else { return ok(o) };
    if d.iter().any(|v| !v.number().is_finite()) {
        o.set(ctx::DASH, old);
    } else if d.len() % 2 == 1 {
        o.set(ctx::DASH, Value::from(d.iter().chain(d.iter()).cloned().collect::<Vec<_>>()));
    }
    ok(o)
}
fn color(v: &Value) -> Option<Color> {
    if let Some(c) = v.as_color() {
        return Some(c);
    }
    let s = v.text();
    let (name, values) = s.trim().strip_suffix(')')?.split_once('(')?;
    let mut channels = values.split(',').map(|s| {
        let s = s.trim();
        let pct = s.ends_with('%');
        Some((s.trim_end_matches('%').parse::<f32>().ok()?, pct))
    });
    let mut next = |scale: f32| {
        let (n, pct) = channels.next()??;
        Some(n / if pct { 100. } else { scale })
    };
    let hsl = matches!(name, "hsl" | "hsla");
    if !hsl && !matches!(name, "rgb" | "rgba") {
        return None;
    }
    let x = next(if hsl { 360. } else { 255. })?;
    let y = next(255.)?;
    let z = next(255.)?;
    let a = if name.ends_with('a') { next(1.)? } else { 1. };
    Some(if hsl { dux_engine::color::from_hsl(x, y, z, a) } else { dux_engine::color::clamped(x, y, z, a) })
}
fn stroke(o: &Obj) -> Stroke {
    let w = o.num(ctx::WIDTH).max(0.001);
    let dash = match o.get(ctx::DASH) {
        Value::Array(a) => a.iter().map(|v| v.number() / w).collect(),
        _ => vec![],
    };
    Stroke {
        width: w,
        cap: match &*o.string(ctx::CAP) {
            "round" => Cap::Round,
            "square" => Cap::Square,
            _ => Cap::Flat,
        },
        join: match &*o.string(ctx::JOIN) {
            "round" => Join::Round,
            "bevel" => Join::Bevel,
            _ => Join::Miter,
        },
        miter_limit: o.num(ctx::LIMIT),
        dash,
        dash_offset: o.num(ctx::OFFSET) / w,
    }
}
fn draw_path(o: &Obj, pen: bool) -> R {
    let s = state(o);
    let matrix = s.matrix.get();
    let Some(inverse) = matrix.inverse() else { return ok(o) };
    let mut p = s.path.borrow().clone();
    if let Some(pattern) = o.obj(if pen { ctx::STROKE } else { ctx::FILL })
        && pattern.is_class(&PATTERN)
    {
        let saved = s.clips.borrow().clone();
        let mut line = stroke(o);
        line.width *= matrix.0[0].hypot(matrix.0[1]);
        let bounds =
            inverse.map_rect(p.control_box().inflate(line.width / 2. * line.miter_limit.max(std::f64::consts::SQRT_2)));
        let mask = PathCmd {
            path: Rc::new(p),
            fill: (!pen).then(|| (Paint::Solid(Color::WHITE), rule(o))),
            stroke: pen.then_some((Paint::Solid(Color::WHITE), line)),
            antialias: true,
        };
        Rc::make_mut(&mut s.clips.borrow_mut()).push(mask);
        let result = tile(o, &pattern, bounds);
        s.clips.replace(saved);
        return result;
    }
    path::map(&mut p, inverse);
    let c = paint(&o.get(if pen { ctx::STROKE } else { ctx::FILL }))?;
    if let Paint::Solid(color) = c
        && !pen
        && let Some(r) = raster::rectangular(&p)
        && let Some(canvas) = o.parent()
        && s.draw_box(o, &canvas, r, color, false)
    {
        if !s.busy.get() {
            item::update(&canvas);
        }
        return ok(o);
    }
    let p = Rc::new(p);
    let (fill, stroke) = if pen { (None, Some((c, stroke(o)))) } else { (Some((c, rule(o))), None) };
    emit(o, Cmd::from(PathCmd { path: p, fill, stroke, antialias: true }), matrix, false)
}
fn tile(o: &Obj, p: &Obj, r: Rect) -> R {
    let Some((source, mut sampling, src)) = picture(o, &p.get(pattern::IMAGE)) else { return ok(o) };
    let repeat = p.string(pattern::REPEAT);
    let mut dst = r;
    if matches!(&*repeat, "repeat" | "repeat-x") {
        sampling.wrap_x = Wrap::Repeat
    } else {
        dst = dst.intersect(Rect::new(0., dst.y, src.w, dst.h))
    }
    if matches!(&*repeat, "repeat" | "repeat-y") {
        sampling.wrap_y = Wrap::Repeat
    } else {
        dst = dst.intersect(Rect::new(dst.x, 0., dst.w, src.h))
    }
    emit(
        o,
        Cmd::from(ImageCmd { source, sampling, src: dst, dst, radii: [0.; 4], tint: Color::WHITE }),
        state(o).matrix.get(),
        false,
    )
}
fn draw_rect(o: &Obj, a: &[Value], mode: u8) -> R {
    // A negative size goes the other way.
    let r = rect(a);
    let r = Rect::new(r.x.min(r.right()), r.y.min(r.bottom()), r.w.abs(), r.h.abs());
    let s = state(o);
    if mode == 1 {
        let saved = s.path.take();
        rectangle(o, a)?;
        let result = draw_path(o, true);
        *s.path.borrow_mut() = saved;
        return result;
    }
    let fill = if mode == 2 {
        Paint::Solid(Color::WHITE)
    } else if let Some(c) = s.fill.get() {
        Paint::Solid(c)
    } else {
        match o.get(ctx::FILL) {
            Value::Object(p) if p.is_class(&PATTERN) => return tile(o, &p, r),
            v => {
                s.fill.set(v.as_color());
                paint(&v)?
            }
        }
    };
    if let Paint::Solid(color) = fill
        && let Some(canvas) = o.parent()
        && s.draw_box(o, &canvas, r, color, mode == 2)
    {
        if !s.busy.get() {
            item::update(&canvas);
        }
        return ok(o);
    }
    let command = if s.matrix.get().is_skewed() {
        // The soft edges of a box would be wrong in its corners.
        let mut b = Builder::default();
        b.append(Element::Rectangle { rect: r, radii: [0.; 4], bevel: [false; 4] }, Default::default());
        Cmd::from(PathCmd {
            path: Rc::new(b.path),
            fill: Some((fill, FillRule::NonZero)),
            stroke: None,
            antialias: true,
        })
    } else {
        let (radii, border_color) = ([0.; 4], Color::TRANSPARENT);
        Cmd::from(RectCmd { rect: r, fill, radii, border: 0., border_color, antialias: true })
    };
    emit(o, command, s.matrix.get(), mode == 2)
}
class! {GRADIENT "CanvasGradient",mod grad{
    state: |_|Rc::new(Gradient::default());
    methods{"addColorStop"=>stop;}
}}
#[derive(Default)]
struct Gradient {
    kind: Cell<u8>,
    args: Cell<[f64; 6]>,
    stops: RefCell<Vec<(f32, Color)>>,
}
impl Native for Gradient {}
fn gradient(o: &Obj, a: &[Value], kind: u8) -> R {
    let (n, name) = [(4, "Linear"), (6, "Radial"), (3, "Conical")][usize::from(kind)];
    if a.len() < n {
        return ok(o);
    }
    let a = &numbers(o, a, 0, n, 0)?[..n];
    if a.iter().any(|v| !v.number().is_finite()) || kind == 1 && num(a, 2).min(num(a, 5)) < 0. {
        return Err(Error::new(format!("create{name}Gradient(): Incorrect arguments")));
    }
    let g = Obj::of(o.engine(), &GRADIENT);
    g.set_script_owned(true);
    let s = g.state::<Gradient>().unwrap();
    s.kind.set(kind);
    s.args.set(std::array::from_fn(|i| num(a, i)));
    Ok(Value::Object(g))
}
fn stop(o: &Obj, a: &[Value]) -> R {
    if a.len() < 2 {
        return ok(o);
    }
    let a = &numbers(o, a, 0, 1, 0)?;
    if !(0. ..=1.).contains(&num(a, 0)) {
        return Err(Error::new("CanvasGradient: parameter offset out of range"));
    }
    let c = a.get(1).and_then(color).ok_or_else(|| Error::new("invalid gradient color"))?;
    let mut stops = o.state::<Gradient>().unwrap().stops.borrow_mut();
    stops.push((num(a, 0) as f32, c));
    stops.sort_by(|a, b| a.0.total_cmp(&b.0));
    ok(o)
}
fn paint(v: &Value) -> Result<Paint, Error> {
    if let Some(c) = v.as_color() {
        return Ok(Paint::Solid(c));
    }
    let Value::Object(g) = v else { return Err(Error::new("invalid paint style")) };
    let s = g.state::<Gradient>().ok_or_else(|| Error::new("expected a gradient"))?;
    let stops = Stops(s.stops.borrow().clone());
    if stops.0.is_empty() {
        return Ok(Paint::Solid(Color::TRANSPARENT));
    }
    let [x, y, a, b, c, d] = s.args.get();
    let from = Point::new(x, y);
    Ok(match s.kind.get() {
        0 => Paint::Linear { from, to: Point::new(a, b), stops, spread: Spread::Pad },
        1 => Paint::Radial {
            center: Point::new(b, c),
            radius: d,
            focal: from,
            focal_radius: a,
            stops,
            spread: Spread::Pad,
        },
        _ => Paint::Conical { center: from, angle: -a.to_degrees(), stops },
    })
}
class! {PATTERN "CanvasPattern",mod pattern{props{IMAGE "image":Ty::Var; REPEAT "repeat":Ty::String;}}}
fn pattern(o: &Obj, a: &[Value]) -> R {
    let p = Obj::of(o.engine(), &PATTERN);
    p.set_script_owned(true);
    p.set(pattern::IMAGE, a.first().cloned().unwrap_or_default());
    p.set(pattern::REPEAT, a.get(1).cloned().unwrap_or_else(|| Value::str("repeat")));
    Ok(Value::Object(p))
}
fn picture(o: &Obj, v: &Value) -> Option<(TextureSource, dux_scene::Sampling, Rect)> {
    if let Some(p) = raster::image_data(o, v) {
        let r = Rect::new(0., 0., p.width.into(), p.height.into());
        return Some((TextureSource::Pixels(Rc::new(p)), Default::default(), r));
    }
    let i = if let Some(i) = v.as_object() {
        i
    } else {
        o.parent()?.state::<Canvas>()?.images.borrow().get(&*v.text()).cloned()?
    };
    let (source, sampling) = if i.is_class(&CANVAS) {
        let pixels = state(&i.obj(canvas::CONTEXT)?).pixels(&i).ok()?;
        (TextureSource::Pixels(pixels), Default::default())
    } else {
        image::texture(&i)?
    };
    let (width, height) = source.size()?;
    let src = Rect::new(0., 0., width.into(), height.into());
    Some((source, sampling, src))
}
fn draw_image(o: &Obj, a: &[Value]) -> R {
    if !matches!(a.len(), 3 | 5 | 9) {
        return ok(o);
    }
    let a = &numbers(o, a, 1, a.len() - 1, 1)?;
    if a[1..].iter().any(|v| !v.number().is_finite()) {
        return ok(o);
    }
    let Some((source, sampling, mut src)) = a.first().and_then(|v| picture(o, v)) else { return ok(o) };
    let dst = match a.len() {
        3 => Rect::new(num(a, 1), num(a, 2), src.w, src.h),
        5 => rect(&a[1..]),
        _ => {
            src = rect(&a[1..]);
            rect(&a[5..])
        }
    };
    emit(
        o,
        Cmd::from(ImageCmd { source, src, dst, sampling, tint: Color::WHITE, radii: [0.; 4] }),
        state(o).matrix.get(),
        false,
    )
}
fn font(o: &Obj) -> FontSpec {
    let style = o.string(ctx::FONT);
    let mut f = FontSpec::default();
    let mut family = Vec::new();
    for token in style.split_whitespace() {
        match token {
            "italic" | "oblique" => f.italic = true,
            "normal" => {}
            s if s.ends_with("pt") => f.pixel_size = s.trim_end_matches("pt").parse::<f32>().unwrap_or(10.) * 4. / 3.,
            "bold" => f.weight = 700,
            s if s.ends_with("px") => f.pixel_size = s.trim_end_matches("px").parse().unwrap_or(10.),
            s if s.parse::<u16>().is_ok() => f.weight = s.parse().unwrap(),
            _ => family.push(token),
        }
    }
    f.families = family.join(" ").split(',').map(|s| s.trim().trim_matches(['\'', '"']).into()).collect();
    f
}
fn measure(o: &Obj, a: &[Value]) -> R {
    let width = host::text(o.engine()).map_or(0., |t| t.advance(&key(a), &font(o)));
    Ok(o.engine().js().object(&[("width", width.into())]))
}
/// With a pen, filled, or only added to the path.
fn text(o: &Obj, a: &[Value], pen: Option<bool>) -> R {
    if a.len() < 3 {
        return ok(o);
    }
    // That can run script, which finds the program's path.
    let a = &numbers(o, a, 1, 2, 1)?;
    if !num(a, 1).is_finite() || !num(a, 2).is_finite() {
        return ok(o);
    }
    let Some(pen) = pen else { return text_path(o, a) };
    let saved = state(o).path.take();
    let result = text_path(o, a).and_then(|_| draw_path(o, pen));
    *state(o).path.borrow_mut() = saved;
    result
}
fn text_path(o: &Obj, a: &[Value]) -> R {
    let Some(t) = host::text(o.engine()) else { return Err(Error::new("text engine unavailable")) };
    let f = font(o);
    let text = key(a);
    let mut origin = pt(a, 1);
    let metrics = t.metrics(&f);
    let width = t.advance(&text, &f);
    origin.x -= match &*o.string(ctx::ALIGN) {
        "center" => width / 2.,
        "end" | "right" => width,
        _ => 0.,
    };
    origin.y -= match &*o.string(ctx::BASELINE) {
        "top" | "hanging" => 0.,
        "middle" => metrics.height / 2.,
        "bottom" => metrics.height,
        _ => metrics.ascent,
    };
    let mut p = t.outline(&text, &f);
    // Qt doesn't heed a width at most.
    let m = Affine::translate(origin.x, origin.y + metrics.ascent);
    path::map(&mut p, state(o).matrix.get().then_inner(m));
    state(o).path.borrow_mut().0.extend(p.0);
    ok(o)
}
pub fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("Canvas", &CANVAS)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::create;
    #[test]
    fn paint_is_coalesced() {
        let o = create(
            r##"import QtQuick
Canvas {
    width: 70; height: 40
    property int count: 0
    onPaint: {
        ++count
        let c=getContext("2d")
        c.reset()
        let g=c.createLinearGradient(0,0,70,0)
        g.addColorStop(1,"blue")
        g.addColorStop(0,"red")
        c.fillStyle=g
        c.fillRect(0,0,70,40)
        c.save()
        c.translate(5,3)
        c.beginPath()
        c.moveTo(0,0)
        c.lineTo(10,10)
        c.stroke()
        c.restore()
    }
}"##,
        );
        request(&o, item::local_rect(&o));
        o.engine().poll();
        assert_eq!(o.get_named("count").unwrap().number(), 1.);
        let ctx = o.obj(canvas::CONTEXT).unwrap();
        let cmds = state(&ctx).display(&o).unwrap();
        assert!(matches!(&cmds[0], Cmd::Rect(r) if matches!(r.fill, Paint::Linear { .. })));
        assert!(matches!(&cmds[1],Cmd::Save{transform,..} if *transform==Affine::translate(5.,3.)));
        let Cmd::Path(p) = &cmds[2] else { panic!() };
        assert_eq!(p.path.0[1], PathEl::Line(Point::new(10., 10.)));
        let first = item::tree(&o);
        request(&o, item::local_rect(&o));
        o.engine().poll();
        assert!(!Rc::ptr_eq(&first, &item::tree(&o)));
        assert_eq!(state(&ctx).ops.borrow().len(), 2)
    }
    #[test]
    fn clip_and_composite() {
        let o = create(
            r#"import QtQuick
Canvas {
    width: 160; height: 80
    onPaint: {
        const c = getContext("2d")
        c.beginPath()
        c.arc(16, 16, 12, 0, Math.PI*2)
        c.clip()
        c.fillRect(0, 0, 64, 32)
        c.globalCompositeOperation="source-in"
        c.fillRect(0, 0, 32, 32)
    }
}"#,
        );
        o.engine().poll();
        let ctx = o.obj(canvas::CONTEXT).unwrap();
        let s = state(&ctx);
        assert!(matches!(s.display(&o).unwrap().last(), Some(Cmd::Image(_))));
        s.ops.borrow_mut().pop();
        assert!(matches!(s.display(&o).unwrap().last(), Some(Cmd::Shader(_))));
        s.clips.take();
        draw_rect(&ctx, &[0.into(), 0.into(), 160.into(), 80.into()], 0).unwrap();
        assert!(matches!(s.display(&o).unwrap().last(), Some(Cmd::Shader(_))))
    }
    /// Commands, those in textures too, and the most textures inside each other.
    fn size(cmds: &[Cmd]) -> (usize, usize) {
        cmds.iter().fold((cmds.len(), 0), |(n, deep), c| {
            let (m, below) = match c {
                Cmd::Texture(t) => size(&t.list.cmds),
                _ => return (n, deep),
            };
            (n + m, deep.max(below + 1))
        })
    }
    fn canvas(paint: &str) -> crate::fixture::Root {
        create(format!(
            "import QtQuick
Canvas {{
    width: 64; height: 48
    property int k: 0
    onPaint: {{ const c = getContext('2d'); k++; {paint} }}
}}"
        ))
    }
    fn paints(o: &Obj, n: usize, mut each: impl FnMut(&Context)) {
        for _ in 0..n {
            request(o, item::local_rect(o));
            o.engine().poll();
            each(state(&o.obj(canvas::CONTEXT).unwrap()));
        }
    }
    #[test]
    fn repaints_add_nothing_up() {
        for (paint, most, deep) in [
            (
                "c.fillStyle='navy'; c.fillRect(0,0,64,48); c.beginPath(); c.lineTo(0,k%48); c.lineTo(64,9); c.stroke()",
                4,
                0,
            ),
            ("c.beginPath(); c.rect(0,0,64,48); c.fill(); c.clearRect(4,4,9,9)", 16, 2),
            ("c.clearRect(4,4,40,40); c.fillRect(8+k%9,8,9,9)", 4, 0),
            ("c.fillRect(0,0,3,48); c.clearRect(2,4,40,40); c.fillRect(8+k%9,8,9,9)", 1200, 40),
            ("c.beginPath(); c.moveTo(k%64,0); c.lineTo(9,48); c.stroke()", 1100, 0),
            ("c.beginPath(); c.arc(32,24,20,0,7); c.clip(); c.fillRect(k%60,0,4,48)", 1200, 1),
            ("c.globalCompositeOperation='xor'; c.fillStyle='#80ff0000'; c.fillRect(k%60,0,9,48)", 200, 40),
            ("c.shadowColor='red'; c.shadowBlur=4; c.fillRect(k%60,5,9,9)", 1, 0),
            ("c.clearRect(0,4,64,20); c.beginPath(); c.moveTo(0,14); c.lineTo(64,10+k%5); c.stroke()", 4, 0),
            ("c.putImageData(c.createImageData(256,256),k%9,0,0,0,256,256)", 32, 0),
        ] {
            for shown in [true, false] {
                let o = canvas(paint);
                paints(&o, 2500, |s| {
                    assert!(s.ops.borrow().len() <= 1100, "{paint}");
                    if shown {
                        let (n, d) = size(&s.display(&o).unwrap());
                        assert!(n <= most && d <= deep, "{paint}: {n} commands, {d} deep");
                    }
                });
            }
        }
    }
    /// What a script knows of its names and of the context while it draws, as Qt 6.12.1 has it.
    /// Round ends thinner than two pixels need masks, and a frame has room for so many.
    #[test]
    fn many_thin_lines_become_a_picture() {
        for (width, one) in [(1, true), (3, false)] {
            let o = canvas(&format!(
                "c.lineWidth = {width}; c.lineCap = 'round'
                for (let i = 0; i < 12000; i++) {{ c.beginPath(); c.moveTo(0, i % 9); c.lineTo(64, 48 - i % 7); c.stroke() }}"
            ));
            paints(&o, 1, |s| assert_eq!(s.display(&o).unwrap().len() == 1, one, "{width}"));
        }
    }
    #[test]
    fn a_script_reads_what_it_changes_while_it_draws() {
        let o = create(
            r#"import QtQuick
Canvas {
    id: cv
    width: 64; height: 48
    property int k: 0
    property int twice: k * 2
    property var read: []
    onPaint: {
        const c = getContext("2d"), r = [];
        for (let i = 0; i < 3; i++) {
            r.push(k, twice, c.lineWidth, c.globalAlpha);
            k++;
            c.save();
            c.lineWidth = i + 2;
            c.globalAlpha = 0.5;
            r.push(k, twice, c.lineWidth, c.globalAlpha);
            c.fillRect(i, 0, 4, 4);
            c.restore();
            r.push(k, c.lineWidth, c.globalAlpha);
            c.lineWidth = { valueOf() { cv.k += 10; c.miterLimit = 3 + i; return 7 } };
            r.push(k, twice, c.lineWidth, c.miterLimit);
            c.fillRect({ valueOf() { cv.k += 10; return 1 } }, 0, 2, 2);
            r.push(k, twice);
            c.reset();
            r.push(c.lineWidth, c.miterLimit, c.fillStyle);
        }
        read = r.join();
    }
}"#,
        );
        o.engine().poll();
        assert_eq!(
            o.get_named("read").unwrap().to_string(),
            "0,0,1,1,1,2,2,0.5,1,1,1,11,22,7,3,21,42,1,10,#000000,21,42,1,1,22,44,3,0.5,22,1,1,32,64,7,4,42,84,1,10,\
             #000000,42,84,1,1,43,86,4,0.5,43,1,1,53,106,7,5,63,126,1,10,#000000"
        );
    }
    /// Whatever is left out or drawn into a picture, scripts read the same as if each operation had just been drawn.
    #[test]
    fn what_is_let_go_leaves_the_pixels() {
        for seed in 1..60_u32 {
            let mut dice = seed;
            let mut roll = move |n: u32| {
                dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (dice >> 16) % n
            };
            let o = canvas("");
            o.engine().poll();
            let ctx = o.obj(canvas::CONTEXT).unwrap();
            let s = state(&ctx);
            // The thinnest are drawn line by line, and twice where two meet.
            ctx.set(ctx::WIDTH, 2.);
            let mut all = raster::tests::Reference::new(64, 48);
            for n in 0..400 {
                let place = [Affine::IDENTITY, Affine::translate(3., 2.), Affine::scale(1.5, 1.5)][roll(3) as usize];
                let half = f64::from(roll(5) / 4) / 2.;
                let (x, y) = (f64::from(roll(50)) - 5. + half, f64::from(roll(40)) - 5.);
                let (w, h) = (f64::from(roll(40)), f64::from(roll(30)));
                let r = if roll(12) == 0 { Rect::new(-9., -9., 90., 90.) } else { Rect::new(x, y, w, h) };
                let color = Color::from_u8(roll(256) as u8, 90, 9, if roll(3) == 0 { 99 } else { 255 });
                let modes = ["source-over", "source-over", "copy", "destination-out", "xor", "lighter", "qt-clear"];
                ctx.set(ctx::MODE, Value::str(modes[roll(7) as usize]));
                ctx.set(ctx::ALPHA, if roll(4) == 0 { 0.5 } else { 1. });
                s.path.take();
                s.clips.take();
                let clear = roll(3) == 0;
                // tiny-skia lets this one change half covered pixels beside its mask.
                let leaks = !clear && &*ctx.string(ctx::MODE) == "copy";
                if roll(5) == 0 && !leaks {
                    // Of straight lines: how tiny-skia covers the edge of a curve depends on how much of it is there.
                    let corners = [(x, y - 15.), (x + 15., y), (x, y + 15.), (x - 15., y)];
                    corners.iter().for_each(|(x, y)| drop(add(&ctx, Element::Line(Point::new(*x, *y)))));
                    clip(&ctx, &[]).unwrap();
                }
                if clear || roll(2) == 0 {
                    // Mostly some at once, a few paints after each other.
                    let several = roll(9) as i32;
                    s.matrix.set(place);
                    ctx.set(ctx::FILL, Value::Color(color));
                    for i in 0..=several {
                        let r = r.translate(f64::from(i * 5), f64::from(i % 3 * 4));
                        let size = if several > 4 { (4., 3.) } else { (r.w, r.h) };
                        let r = Rect::new(r.x, r.y, size.0, size.1);
                        let fill = Paint::Solid(color);
                        let border_color = Color::TRANSPARENT;
                        let radii = [0.; 4];
                        let cmd =
                            Cmd::from(RectCmd { rect: r, fill, radii, border: 0., border_color, antialias: true });
                        all.draw(&ctx, &cmd, place, color, clear);
                        let of = [r.x, r.y, r.w, r.h].map(Value::Number);
                        draw_rect(&ctx, &of, if clear { 2 } else { 0 }).unwrap();
                    }
                    s.matrix.set(Affine::IDENTITY);
                } else {
                    let mut b = Builder::default();
                    b.append(Element::Rectangle { rect: r, radii: [0.; 4], bevel: [false; 4] }, Default::default());
                    let stroke = (roll(2) == 0).then(|| (Paint::Solid(color), stroke(&ctx)));
                    let fill = stroke.is_none().then_some((Paint::Solid(color), FillRule::NonZero));
                    let cmd = Cmd::from(PathCmd { path: Rc::new(b.path), fill, stroke, antialias: true });
                    emit(&ctx, cmd.clone(), place, clear).unwrap();
                    all.draw(&ctx, &cmd, place, color, clear);
                }
                if roll(9) == 0 {
                    s.turn_over();
                }
                if roll(3) == 0 {
                    s.display(&o).unwrap();
                }
                if roll(20) == 0 {
                    let off = all.off(&s.pixels(&o).unwrap().rgba);
                    // tiny-skia rounds up in each step: five translucent boxes through a clip come to 5.46, drawn one by one too.
                    assert!(off <= 6., "seed {seed}, operation {n}: {off}");
                }
            }
        }
    }
}
