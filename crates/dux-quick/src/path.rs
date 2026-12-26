//! Path geometry shared by Shapes, PathView and PathAnimation.
use crate::{
    host,
    svgpath::{Arc, Builder, Element, Sample, Sampler},
};
use dux_engine::builtin::QT_OBJECT;
use dux_engine::{Engine, Native, Obj, Slot, Ty, Value, class};
use dux_scene::{Affine, Path, PathEl, Point, Rect, Size, TextRequest};
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

class! {
    pub PATH "Path":QT_OBJECT,mod path{
        state:|o|{o.set_quiet(path::SCALE,Value::Size(Size::new(1.,1.)));Rc::new(State::default())};
        default:"pathElements";
        tells: true;
        props{
            ELEMENTS "pathElements":Ty::List("PathElement");
            X "startX":Ty::Real; Y "startY":Ty::Real;
            CLOSED "closed":Ty::Bool,flag::COMPUTED|flag::READONLY;
            SIMPLIFY "simplify":Ty::Bool;
            SCALE "scale":Ty::Size;
            ASYNC "asynchronous":Ty::Bool;
        }
        signals{ CHANGED "changed"; }
        methods{ "pointAtPercent"=> |o,a| Ok(Value::Point(point_at(o,a.first().map_or(0.,Value::number)))); }
    }
}
class! {
    pub ELEMENT "PathElement":QT_OBJECT,mod element{
        kind:Kind::Abstract("");
        state: |_|Rc::new(ElementState::default());
        tells: true;
        signals{ CHANGED "changed"; }
    }
}
class! {
    pub END "QQuickCurve":ELEMENT,mod end{
        kind:Kind::Abstract("");
        props{ X "x":Ty::Real; Y "y":Ty::Real; RX "relativeX":Ty::Real; RY "relativeY":Ty::Real; }
    }
}
class! {pub MOVE "PathMove":END,mod mov{}}
class! {pub LINE "PathLine":END,mod line{}}
class! {pub CURVE "PathCurve":END,mod curve{}}
class! {pub QUAD "PathQuad":END,mod quad{props{
    X "controlX":Ty::Real; Y "controlY":Ty::Real; RX "relativeControlX":Ty::Real; RY "relativeControlY":Ty::Real;
}}}
class! {pub CUBIC "PathCubic":END,mod cubic{props{
    X1 "control1X":Ty::Real; Y1 "control1Y":Ty::Real; X2 "control2X":Ty::Real; Y2 "control2Y":Ty::Real;
    RX1 "relativeControl1X":Ty::Real; RY1 "relativeControl1Y":Ty::Real;
    RX2 "relativeControl2X":Ty::Real; RY2 "relativeControl2Y":Ty::Real;
}}}
class! {pub ARC "PathArc":END,mod arc{
    props{ RX "radiusX":Ty::Real; RY "radiusY":Ty::Real; LARGE "useLargeArc":Ty::Bool; DIRECTION "direction":Ty::Enum("ArcDirection"); ROTATION "xAxisRotation":Ty::Real; }
    enums{"ArcDirection"{Clockwise=0,Counterclockwise=1}}
}}
class! {pub ANGLE "PathAngleArc":END,mod angle{props{
    X "centerX":Ty::Real; Y "centerY":Ty::Real; RX "radiusX":Ty::Real; RY "radiusY":Ty::Real;
    START "startAngle":Ty::Real; SWEEP "sweepAngle":Ty::Real; MOVE "moveToStart":Ty::Bool=>Def::Bool(true);
}}}
class! {pub POLY "PathPolyline":END,mod poly{props{START "start":Ty::Point,flag::READONLY; PATH "path":Ty::Array;}}}
class! {pub MULTI "PathMultiline":END,mod multi{props{START "start":Ty::Point,flag::READONLY; PATHS "paths":Ty::Array;}}}
class! {pub SVG "PathSvg":END,mod svg{props{DATA "path":Ty::String;}}}
class! {pub RECT "PathRectangle":END,mod rect{props{
    W "width":Ty::Real; H "height":Ty::Real; ADJUST "strokeAdjustment":Ty::Real;
    R "radius":Ty::Real; TL "topLeftRadius":Ty::Real,flag::RESET; TR "topRightRadius":Ty::Real,flag::RESET;
    BL "bottomLeftRadius":Ty::Real,flag::RESET; BR "bottomRightRadius":Ty::Real,flag::RESET;
    BEVEL "bevel":Ty::Bool; BTL "topLeftBevel":Ty::Bool,flag::RESET; BTR "topRightBevel":Ty::Bool,flag::RESET;
    BBL "bottomLeftBevel":Ty::Bool,flag::RESET; BBR "bottomRightBevel":Ty::Bool,flag::RESET;
}}}
class! {pub TEXT "PathText":ELEMENT,mod text{props{
    X "x":Ty::Real; Y "y":Ty::Real; W "width":Ty::Real,flag::READONLY; H "height":Ty::Real,flag::READONLY;
    TEXT "text":Ty::String; FONT "font":Ty::Font;
}}}
class! {pub ATTRIBUTE "PathAttribute":ELEMENT,mod attr{props{NAME "name":Ty::String; VALUE "value":Ty::Real;}}}
class! {pub PERCENT "PathPercent":ELEMENT,mod percent{props{VALUE "value":Ty::Real;}}}

#[derive(Default)]
struct ElementState {
    explicit: Cell<u64>,
}
impl ElementState {
    fn has(&self, s: Slot) -> bool {
        self.explicit.get() & (1 << s) != 0
    }
    fn inherit(&self, o: &Obj, base: Slot) {
        for s in base + 1..=base + 4 {
            if !self.has(s) && !o.get(s).same(&o.get(base)) {
                o.set_quiet(s, o.get(base));
                o.announce(s)
            }
        }
    }
}
impl Native for ElementState {
    fn filter(&self, _: &Obj, s: Slot, v: Value) -> Option<Value> {
        if s < 64 {
            self.explicit.set(self.explicit.get() | 1 << s)
        }
        Some(v)
    }
    fn reset(&self, o: &Obj, s: Slot) -> bool {
        if !o.is_class(&RECT) || !(rect::TL..=rect::BBR).contains(&s) {
            return false;
        }
        self.explicit.set(self.explicit.get() & !(1 << s));
        self.inherit(o, if s < rect::BEVEL { rect::R } else { rect::BEVEL });
        o.emit(element::CHANGED, &[]);
        true
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if o.is_class(&RECT) && matches!(s, rect::R | rect::BEVEL) {
            self.inherit(o, s)
        }
        if (o.is_class(&POLY) || o.is_class(&MULTI)) && s == poly::PATH {
            let start = lines(o).first().and_then(|l| l.first()).copied().unwrap_or_default();
            o.set(poly::START, Value::Point(start))
        }
        if o.is_class(&TEXT)
            && matches!(s, text::TEXT | text::FONT)
            && let Some(t) = host::text(o.engine())
            && let Some(f) = o.get(text::FONT).as_font()
        {
            let r = t.layout(&TextRequest::new(o.string(text::TEXT), (*f).clone())).ink();
            o.set_together(&[(text::W, r.w.into()), (text::H, r.h.into())])
        }
    }
    fn announced(&self, o: &Obj, _: Slot) {
        o.emit(element::CHANGED, &[])
    }
}

fn lines(o: &Obj) -> Vec<Vec<Point>> {
    let points = |v: &Value| -> Vec<Point> {
        let a = match v {
            Value::Js(js) => o.engine().js().unpack(js, Ty::Array),
            _ => Some(v.clone()),
        };
        let Some(Value::Array(a)) = a else { return vec![] };
        a.iter()
            .filter_map(|v| match v {
                Value::Point(p) => Some(*p),
                Value::Vec2([x, y]) => Some(Point::new((*x).into(), (*y).into())),
                Value::Js(j) => {
                    if let Some(Value::Point(p)) = o.engine().js().unpack(j, Ty::Point) {
                        Some(p)
                    } else {
                        None
                    }
                }
                _ => None,
            })
            .collect()
    };
    let v = o.get(poly::PATH);
    if o.is_class(&MULTI)
        && let Value::Array(a) = v
    {
        a.iter().map(points).collect()
    } else {
        vec![points(&v)]
    }
}

#[derive(Default)]
struct State(RefCell<Option<Rc<Geometry>>>, Cell<[bool; 2]>);
impl Native for State {
    fn filter(&self, _: &Obj, s: Slot, v: Value) -> Option<Value> {
        if matches!(s, path::X | path::Y) {
            let mut explicit = self.1.get();
            explicit[s - path::X] = true;
            self.1.set(explicit);
        }
        Some(v)
    }
    fn complete(&self, o: &Obj) {
        invalidate(o)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if s == path::SIMPLIFY {
            invalidate(o)
        }
    }
    fn announced(&self, o: &Obj, s: Slot) {
        if matches!(s, path::X | path::Y | path::SCALE) {
            invalidate(o)
        }
    }
    fn append(&self, o: &Obj, s: Slot, el: &Obj) -> bool {
        if s == path::ELEMENTS {
            let w = o.downgrade();
            el.on(element::CHANGED, move |_, _| {
                if let Some(o) = w.upgrade() {
                    invalidate(&o)
                }
            });
        }
        false
    }
    fn list_changed(&self, o: &Obj, _: Slot) {
        invalidate(o)
    }
    fn read(&self, o: &Obj, s: Slot) -> Value {
        if s == path::CLOSED { Value::Bool(geometry(o).closed) } else { Value::Undefined }
    }
}
pub(crate) fn invalidate(o: &Obj) {
    o.state::<State>().unwrap().0.take();
    if o.is_complete() {
        o.announce(path::CLOSED);
        o.emit(path::CHANGED, &[]);
        crate::shape::path_changed(o);
    }
}
struct Geometry {
    path: Rc<Path>,
    sampler: OnceCell<Sampler>,
    closed: bool,
    percent: Vec<(f64, f64)>,
    attrs: Vec<(Rc<str>, f64, f64)>,
}
impl Geometry {
    // Drawing the outline needs no arc lengths. Subdivide the curves
    // only for consumers that actually need a distance or position.
    fn sampler(&self) -> &Sampler {
        self.sampler.get_or_init(|| Sampler::new(&self.path))
    }
}
fn geometry(o: &Obj) -> Rc<Geometry> {
    let state = o.state::<State>().expect("Path");
    if let Some(g) = state.0.borrow().clone() {
        return g;
    }
    let g = Rc::new(build(o, Point::default()));
    *state.0.borrow_mut() = Some(g.clone());
    g
}
pub fn outline(o: &Obj) -> Rc<Path> {
    geometry(o).path.clone()
}
pub fn sample(o: &Obj, progress: f64) -> Sample {
    let g = geometry(o);
    g.sampler().sample(interpolate(g.percent.iter().copied(), progress))
}
pub fn point_at(o: &Obj, progress: f64) -> Point {
    sample(o, progress).point
}
pub fn attribute(o: &Obj, name: &str, progress: f64) -> f64 {
    let g = geometry(o);
    let at = interpolate(g.percent.iter().copied(), progress);
    interpolate(g.attrs.iter().filter(|(n, _, _)| **n == *name).map(|(_, x, y)| (*x, *y)), at)
}
/// The names of its `PathAttribute`s.
pub fn attributes(o: &Obj) -> Vec<Rc<str>> {
    let mut all: Vec<Rc<str>> = Vec::new();
    for (n, ..) in &geometry(o).attrs {
        if !all.contains(n) {
            all.push(n.clone());
        }
    }
    all
}
/// In pixels.
pub fn length(o: &Obj) -> f64 {
    geometry(o).sampler().length()
}
/// The place on the path nearest to a point, and how far along it is.
pub fn nearest(o: &Obj, to: Point) -> (Point, f64) {
    const STEPS: usize = 500;
    let at = |t: f64| point_at(o, t);
    let far = |t: f64| {
        let p = at(t);
        (p.x - to.x).powi(2) + (p.y - to.y).powi(2)
    };
    let step = 1. / STEPS as f64;
    let first = (0..=STEPS).map(|i| i as f64 * step).min_by(|a, b| far(*a).total_cmp(&far(*b))).unwrap_or(0.);
    let (mut a, mut b) = ((first - step).max(0.), (first + step).min(1.));
    for _ in 0..40 {
        let third = (b - a) / 3.;
        if far(a + third) <= far(b - third) { b -= third } else { a += third }
    }
    let t = (a + b) / 2.;
    (at(t), t)
}
fn interpolate(points: impl Iterator<Item = (f64, f64)>, at: f64) -> f64 {
    let mut last = None;
    for (x, y) in points {
        if x >= at {
            let Some((u, v)) = last else { return y };
            if x == u {
                return y;
            }
            return v + (y - v) * (at - u) / (x - u);
        }
        last = Some((x, y));
    }
    last.map_or(0., |(_, y)| y)
}
fn pair(o: &Obj, base: Slot, relative: Slot, from: Point) -> Point {
    let flags = o.state::<ElementState>().unwrap();
    let axis = |i: usize, d: f64| if flags.has(relative + i) { d + o.num(relative + i) } else { o.num(base + i) };
    Point::new(axis(0, from.x), axis(1, from.y))
}
/// Missing start coordinates come from the target of this particular run.
pub(crate) fn for_animation(o: &Obj, start: Point) -> impl Fn(f64) -> Sample + 'static {
    let g = build(o, start);
    move |progress| g.sampler().sample(interpolate(g.percent.iter().copied(), progress))
}
fn is_finite(p: Point) -> bool {
    p.x.is_finite() && p.y.is_finite()
}
fn build(o: &Obj, fallback: Point) -> Geometry {
    let mut b = Builder::default();
    let mut percent = vec![(0., 0.)];
    let mut attrs = Vec::new();
    let [x, y] = o.state::<State>().unwrap().1.get();
    let start = Point::new(if x { o.num(path::X) } else { fallback.x }, if y { o.num(path::Y) } else { fallback.y });
    let start = if is_finite(start) { start } else { Point::default() };
    b.append(Element::Move(start), Default::default());
    let elements = o.objects(path::ELEMENTS);
    let mut previous = start;
    for (i, e) in elements.iter().enumerate() {
        let from = b.current();
        if e.is_class(&PERCENT) || e.is_class(&ATTRIBUTE) {
            let d = Sampler::new(&b.path).length();
            if e.is_class(&PERCENT) {
                percent.push((e.num(percent::VALUE), d))
            } else {
                attrs.push((e.string(attr::NAME), d, e.num(attr::VALUE)))
            }
            continue;
        }
        if e.is_class(&TEXT) {
            if let Some(t) = host::text(o.engine())
                && let Some(f) = e.get(text::FONT).as_font()
            {
                let text = e.string(text::TEXT);
                // PathText.y locates the ink's top. Font outlines are relative to the baseline.
                let top = t.tight_bounds(&text, &f).y;
                let mut p = t.outline(&text, &f);
                map(&mut p, Affine::translate(e.num(text::X), e.num(text::Y) - top));
                b.path.0.extend(p.0);
            }
            continue;
        }
        let end = pair(e, end::X, end::RX, from);
        let el = if e.is_class(&MOVE) {
            Element::Move(end)
        } else if e.is_class(&LINE) {
            Element::Line(end)
        } else if e.is_class(&QUAD) {
            Element::Quad(pair(e, quad::X, quad::RX, from), end)
        } else if e.is_class(&CUBIC) {
            Element::Cubic(pair(e, cubic::X1, cubic::RX1, from), pair(e, cubic::X2, cubic::RX2, from), end)
        } else if e.is_class(&CURVE) {
            let next =
                elements.get(i + 1).filter(|n| n.is_class(&CURVE)).map_or(end, |n| pair(n, end::X, end::RX, end));
            let handle = |p: Point, a: Point, b: Point| Point::new(p.x + (b.x - a.x) / 6., p.y + (b.y - a.y) / 6.);
            Element::Cubic(handle(from, previous, end), handle(end, next, from), end)
        } else if e.is_class(&ARC) {
            Element::Arc(
                Arc {
                    radii: Size::new(e.num(arc::RX), e.num(arc::RY)),
                    rotation: e.num(arc::ROTATION),
                    large: e.flag(arc::LARGE),
                    clockwise: e.num(arc::DIRECTION) == 0.,
                },
                end,
            )
        } else if e.is_class(&ANGLE) {
            Element::AngleArc {
                center: Point::new(e.num(angle::X), e.num(angle::Y)),
                radii: Size::new(e.num(angle::RX), e.num(angle::RY)),
                start: e.num(angle::START),
                sweep: e.num(angle::SWEEP),
                move_to_start: e.flag(angle::MOVE),
            }
        } else if e.is_class(&RECT) {
            let d = e.num(rect::ADJUST) / 2.;
            Element::Rectangle {
                rect: Rect::new(end.x, end.y, e.num(rect::W), e.num(rect::H)).inflate(-d),
                radii: [rect::TL, rect::TR, rect::BR, rect::BL].map(|s| (e.num(s) - d).max(0.)),
                bevel: [rect::BTL, rect::BTR, rect::BBR, rect::BBL].map(|s| e.flag(s)),
            }
        } else if e.is_class(&SVG) {
            if let Err(err) = b.svg(&e.string(svg::DATA)) {
                e.warn(&format!("invalid SVG path at {}", err.offset))
            }
            continue;
        } else {
            for points in lines(e) {
                b.append(Element::Polyline(&points), Default::default())
            }
            continue;
        };
        b.append(el, Default::default());
        previous = from;
    }
    // Qt's paths leave out what isn't a number.
    b.path.0.retain(|e| match *e {
        PathEl::Move(p) | PathEl::Line(p) => is_finite(p),
        PathEl::Quad(a, p) => is_finite(a) && is_finite(p),
        PathEl::Cubic(a, b, p) => is_finite(a) && is_finite(b) && is_finite(p),
        PathEl::Close => true,
    });
    let closed = b.current() == start && b.path.0.len() > 1;
    // Percent and attribute markers use the unscaled path.
    if percent.len() > 1 || !attrs.is_empty() {
        let length = Sampler::new(&b.path).length();
        if length > 0. {
            for (_, d) in &mut percent {
                *d /= length
            }
            for (_, d, _) in &mut attrs {
                *d /= length
            }
        }
    }
    percent.push((1., 1.));
    if let Value::Size(size) = o.get(path::SCALE) {
        map(&mut b.path, Affine::scale(size.w, size.h))
    }
    let sampler = OnceCell::new();
    Geometry { path: Rc::new(b.path), sampler, closed, percent, attrs }
}

pub(crate) fn map(path: &mut Path, m: Affine) {
    for el in &mut path.0 {
        *el = match *el {
            PathEl::Move(p) => PathEl::Move(m.map(p)),
            PathEl::Line(p) => PathEl::Line(m.map(p)),
            PathEl::Quad(a, p) => PathEl::Quad(m.map(a), m.map(p)),
            PathEl::Cubic(a, b, p) => PathEl::Cubic(m.map(a), m.map(b), m.map(p)),
            PathEl::Close => PathEl::Close,
        }
    }
}

pub(crate) fn bez(path: &Path) -> kurbo::BezPath {
    let mut b = kurbo::BezPath::new();
    let xy = |p: Point| (p.x, p.y);
    for &el in &path.0 {
        match el {
            PathEl::Move(p) => b.move_to(xy(p)),
            PathEl::Line(p) => b.line_to(xy(p)),
            PathEl::Quad(c, p) => b.quad_to(xy(c), xy(p)),
            PathEl::Cubic(a, c, p) => b.curve_to(xy(a), xy(c), xy(p)),
            PathEl::Close => b.close_path(),
        }
    }
    b
}
pub fn register(e: &Engine) {
    for c in [
        &PATH, &ELEMENT, &LINE, &MOVE, &CUBIC, &QUAD, &CURVE, &SVG, &ARC, &ANGLE, &RECT, &MULTI, &POLY, &TEXT,
        &PERCENT, &ATTRIBUTE,
    ] {
        e.register("QtQuick", &[], &[(c.name, c)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::create;
    #[test]
    fn percentages_and_attributes() {
        let o = create(
            r#"import QtQuick
Path {
    PathAttribute {name:"zoom";value:2}
    PathLine {x: 10;y:0}
    PathPercent {value:0.75}
    PathAttribute {name:"zoom";value:4}
    PathLine {relativeX:10;y:0}
}"#,
        );
        assert!((point_at(&o, 0.75).x - 10.).abs() < 1e-8);
        assert!((attribute(&o, "zoom", 0.375) - 3.).abs() < 1e-8);
        assert!((point_at(&o, 0.875).x - 15.).abs() < 1e-8);
    }
    #[test]
    fn polyline_and_relative_control() {
        let o = create(
            r#"import QtQuick
Path {
    PathPolyline {path:[Qt.point(2,2),Qt.point(8,3)]}
    PathQuad {relativeControlX:2;controlY:1;relativeX:6;relativeY:3}
}"#,
        );
        assert_eq!(outline(&o).0.last(), Some(&PathEl::Quad(Point::new(10., 1.), Point::new(14., 6.))));
    }
}
