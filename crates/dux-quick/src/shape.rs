use crate::{
    gradient::{self, GRADIENT},
    item::{self, ITEM, Visual},
    path::{self, PATH},
    svgpath::Sampler,
};
use dux_engine::{Engine, Native, Obj, Slot, Value, class};
use dux_scene::{
    Affine, Cap, Cmd, Color, DisplayList, FillRule, Join, Paint, Path, PathCmd, PathEl, Point, Rect, Spread, Stroke,
};
use item::item as base;
use kurbo::Shape as _;
use std::{cell::Cell, rc::Rc};

class! {
    pub SHAPE "Shape":ITEM,mod shape{
        state: |_|Rc::<Follows>::default();
        props{
            RENDERER "rendererType":Ty::Enum("RendererType"),flag::READONLY;
            ASYNC "asynchronous":Ty::Bool;
            VENDOR "vendorExtensionsEnabled":Ty::Bool;
            PREFERRED "preferredRendererType":Ty::Enum("RendererType");
            STATUS "status":Ty::Enum("Status"),flag::READONLY;
            CONTAINS "containsMode":Ty::Enum("ContainsMode");
            BOUNDS "boundingRect":Ty::Rect,flag::COMPUTED|flag::READONLY;
            MODE "fillMode":Ty::Enum("FillMode");
            H "horizontalAlignment":Ty::Enum("HAlignment")=>Def::Num(1.);
            V "verticalAlignment":Ty::Enum("VAlignment")=>Def::Num(32.);
        }
        notify {
            "rendererChanged" => "rendererType";
        }
        enums{
            "RendererType"{UnknownRenderer=0,GeometryRenderer=1,NvprRenderer=2,SoftwareRenderer=3,CurveRenderer=4}
            "Status"{Null=0,Ready=1,Processing=2}
            "ContainsMode"{BoundingRectContains=0,FillContains=1}
            "FillMode"{NoResize=0,PreserveAspectFit=1,PreserveAspectCrop=2,Stretch=3}
            "HAlignment"{AlignLeft=1,AlignRight=2,AlignHCenter=4}
            "VAlignment"{AlignTop=32,AlignBottom=64,AlignVCenter=128}
        }
    }
}
class! {
    pub SHAPE_PATH "ShapePath":PATH,mod style{
        state: |o|{o.set_quiet(style::DASH,Value::from(vec![4.into(),2.into()]));Rc::new(Styled::default())};
        tells: true;
        props{
            STROKE "strokeColor":Ty::Color=>Def::Color(1.,1.,1.,1.);
            WIDTH "strokeWidth":Ty::Real=>Def::Num(1.);
            FILL "fillColor":Ty::Color=>Def::Color(1.,1.,1.,1.);
            RULE "fillRule":Ty::Enum("FillRule");
            JOIN "joinStyle":Ty::Enum("JoinStyle")=>Def::Num(64.);
            LIMIT "miterLimit":Ty::Int=>Def::Num(2.);
            CAP "capStyle":Ty::Enum("CapStyle")=>Def::Num(16.);
            STYLE "strokeStyle":Ty::Enum("StrokeStyle")=>Def::Num(1.);
            OFFSET "dashOffset":Ty::Real;
            DASH "dashPattern":Ty::Array;
            GRADIENT "fillGradient":Ty::Object("ShapeGradient");
            HINTS "pathHints":Ty::Enum("PathHints");
            TRANSFORM "fillTransform":Ty::Matrix;
            ITEM "fillItem":Ty::Object("Item");
            TRIM "trim":Ty::Group(&TRIM),flag::CONSTANT|flag::READONLY;
            COSMETIC "cosmeticStroke":Ty::Bool;
            PEN "strokeGradient":Ty::Object("ShapeGradient");
        }
        signals {
            CHANGED_AT_ALL "shapePathChanged";
        }
        enums{
            "FillRule"{OddEvenFill=0,WindingFill=1}
            "JoinStyle"{MiterJoin=0,BevelJoin=64,RoundJoin=128}
            "CapStyle"{FlatCap=0,SquareCap=16,RoundCap=32}
            "StrokeStyle"{SolidLine=1,DashLine=2}
            "PathHints"{PathLinear=1,PathQuadratic=2,PathConvex=4,PathFillOnRight=8,PathSolid=16,PathNonIntersecting=32,PathNonOverlappingControlPointTriangles=64}
        }
    }
}
class! {TRIM "ShapeTrim",mod trim{
    state: |_|Rc::new(Trim);
    props{ START "start":Ty::Real; END "end":Ty::Real=>Def::Num(1.); OFFSET "offset":Ty::Real; }
}}
class! {pub SHAPE_GRADIENT "ShapeGradient":GRADIENT,mod grad{
    kind:Kind::Abstract("");
    props{ SPREAD "spread":Ty::Enum("SpreadMode"); }
    enums{"SpreadMode"{PadSpread=0,ReflectSpread=1,RepeatSpread=2}}
}}
class! {pub LINEAR "LinearGradient":SHAPE_GRADIENT,mod linear{props{
    X1 "x1":Ty::Real; Y1 "y1":Ty::Real; X2 "x2":Ty::Real; Y2 "y2":Ty::Real;
}}}
class! {pub RADIAL "RadialGradient":SHAPE_GRADIENT,mod radial{props{
    X "centerX":Ty::Real; Y "centerY":Ty::Real; R "centerRadius":Ty::Real;
    FX "focalX":Ty::Real; FY "focalY":Ty::Real; FR "focalRadius":Ty::Real;
}}}
class! {pub CONICAL "ConicalGradient":SHAPE_GRADIENT,mod conical{props{
    X "centerX":Ty::Real; Y "centerY":Ty::Real; ANGLE "angle":Ty::Real;
}}}
struct Trim;
impl Native for Trim {
    fn changed(&self, o: &Obj, _: Slot, _: &Value) {
        if let Some(p) = o.parent() {
            path_changed(&p)
        }
    }
}
/// The connections to the gradients of the fill and of the line.
#[derive(Default)]
struct Styled([Cell<u64>; 2]);
impl Native for Styled {
    fn changed(&self, o: &Obj, s: Slot, old: &Value) {
        if !matches!(s, style::GRADIENT | style::PEN) {
            return;
        }
        let connection = &self.0[usize::from(s == style::PEN)];
        if let Some(g) = old.as_object() {
            g.disconnect(connection.take());
        }
        if let Some(g) = o.obj(s) {
            let w = o.downgrade();
            connection.set(g.on(gradient::gradient::UPDATED, move |_, _| {
                if let Some(p) = w.upgrade() {
                    path_changed(&p)
                }
            }));
        }
    }
    fn announced(&self, o: &Obj, s: Slot) {
        if (style::STROKE..=style::PEN).contains(&s) {
            o.emit(style::CHANGED_AT_ALL, &[])
        }
    }
}
/// A shape's path has a signal for all it is, of which its line is one part.
pub(crate) fn path_changed(o: &Obj) {
    if o.is_class(&SHAPE_PATH) {
        o.emit(style::CHANGED_AT_ALL, &[])
    }
}
fn fill_matrix(o: &Obj) -> Affine {
    if let Value::Matrix(v) = o.get(style::TRANSFORM) {
        Affine([v[0], v[4], v[1], v[5], v[3], v[7]].map(f64::from))
    } else {
        Affine::IDENTITY
    }
}

fn brush(o: &Obj, color: Slot, gradient: Slot) -> Option<Paint> {
    if let Some(g) = o.obj(gradient)
        && let Some(stops) = gradient::stops(&g)
    {
        let spread = match g.num(grad::SPREAD) as i32 {
            1 => Spread::Reflect,
            2 => Spread::Repeat,
            _ => Spread::Pad,
        };
        let m = if gradient == style::GRADIENT { fill_matrix(o) } else { Affine::IDENTITY };
        let pt = |s| m.map(Point::new(g.num(s), g.num(s + 1)));
        let k = m.0[0].hypot(m.0[1]);
        return Some(if g.is_class(&LINEAR) {
            Paint::Linear { from: pt(linear::X1), to: pt(linear::X2), spread, stops }
        } else if g.is_class(&RADIAL) {
            Paint::Radial {
                center: pt(radial::X),
                radius: g.num(radial::R) * k,
                focal: pt(radial::FX),
                focal_radius: g.num(radial::FR) * k,
                spread,
                stops,
            }
        } else {
            Paint::Conical {
                center: pt(conical::X),
                angle: g.num(conical::ANGLE) - m.0[1].atan2(m.0[0]).to_degrees(),
                stops,
            }
        });
    }
    let c = o.get(color).as_color().unwrap_or(Color::TRANSPARENT);
    (c.a > 0.).then_some(Paint::Solid(c))
}
/// How far a line reaches to each side. In what is still being made only what is there counts.
fn reach(o: &Obj) -> f64 {
    if brush(o, style::STROKE, style::PEN).is_none() {
        return 0.;
    }
    // Qt reserves room for a square cap at any angle, even on an axis-aligned line.
    let square = !matches!(o.stored_num(style::CAP) as i32, 0 | 32);
    o.stored_num(style::WIDTH) * 0.5 * if square { std::f64::consts::SQRT_2 } else { 1. }
}
fn pen(o: &Obj) -> Stroke {
    let dash = if o.num(style::STYLE) == 2.
        && let Value::Array(a) = o.get(style::DASH)
    {
        a.iter().map(Value::number).filter(|n| *n > 0.).collect()
    } else {
        vec![]
    };
    Stroke {
        width: o.num(style::WIDTH),
        cap: match o.num(style::CAP) as i32 {
            0 => Cap::Flat,
            32 => Cap::Round,
            _ => Cap::Square,
        },
        join: match o.num(style::JOIN) as i32 {
            0 => Join::Miter,
            128 => Join::Round,
            _ => Join::Bevel,
        },
        miter_limit: o.num(style::LIMIT),
        dash,
        dash_offset: o.num(style::OFFSET),
    }
}
fn paths(o: &Obj) -> Vec<Obj> {
    let Value::List(l) = o.get(base::RESOURCES) else { return vec![] };
    l.to_vec().into_iter().filter(|p| p.is_class(&SHAPE_PATH) && !p.is_destroyed()).collect()
}
fn bounds(o: &Obj) -> Rect {
    let mut r = Rect::default();
    for p in paths(o) {
        // Its elements count once either of the two is complete.
        let ready = o.is_complete() || p.is_complete();
        let b = if ready { path::bez(&path::outline(&p)) } else { path::bez(&Path::default()) };
        let b = b.bounding_box();
        let d = reach(&p);
        r = r.union(Rect::new(b.x0 - d, b.y0 - d, b.width() + d + d, b.height() + d + d));
    }
    r
}
/// Follows a change of a path at once: the size is up to the far corner, whatever lies before the origin.
fn resize(o: &Obj) {
    o.announce(shape::BOUNDS);
    let b = bounds(o);
    item::set_implicit_size(o, b.x + b.w, b.y + b.h);
}
fn transform(o: &Obj) -> Affine {
    let mode = o.num(shape::MODE) as i32;
    if mode == 0 {
        return Affine::IDENTITY;
    }
    let b = bounds(o);
    if b.is_empty() {
        return Affine::IDENTITY;
    }
    let r = item::local_rect(o);
    let (mut x, mut y) = (r.w / b.w, r.h / b.h);
    if mode != 3 {
        x = if mode == 1 { x.min(y) } else { x.max(y) };
        y = x
    }
    let align = |a: Slot, d: f64| match o.num(a) as i32 {
        2 | 64 => d,
        4 | 128 => d / 2.,
        _ => 0.,
    };
    Affine([x, 0., 0., y, align(shape::H, r.w - b.w * x) - b.x * x, align(shape::V, r.h - b.h * y) - b.y * y])
}
fn rule(p: &Obj) -> FillRule {
    if p.num(style::RULE) == 0. { FillRule::OddEven } else { FillRule::NonZero }
}
fn trimmed(o: &Obj) -> Rc<Path> {
    let raw = path::outline(o);
    if !o.has_group(style::TRIM) {
        return raw;
    }
    let Some(t) = o.obj(style::TRIM) else { return raw };
    let part = |slot| t.num(slot).clamp(0., 1.);
    let (start, end) = (part(trim::START), part(trim::END));
    let length = (end - start).abs();
    if length >= 1. {
        return raw;
    }
    let from = (start.min(end) + t.num(trim::OFFSET)).rem_euclid(1.);
    let to = from + length;
    let subpaths: Vec<_> =
        raw.0.chunk_by(|_, next| !matches!(next, PathEl::Move(_))).map(|s| Sampler::new(&Path(s.to_vec()))).collect();
    let mut out = Path::default();
    for (from, to) in [(from, to.min(1.)), (0., to - 1.)] {
        cut(&subpaths, from, to, &mut out);
    }
    Rc::new(out)
}
/// Appends what lies between two fractions of the whole length. Each subpath starts anew.
fn cut(subpaths: &[Sampler], from: f64, to: f64, out: &mut Path) {
    let total: f64 = subpaths.iter().map(Sampler::length).sum();
    let mut before = 0.;
    for subpath in subpaths {
        let length = subpath.length();
        let (a, b) = ((from * total - before).max(0.), (to * total - before).min(length));
        before += length;
        // Rounding must not leave a dot where one of the two ends.
        if b - a < 1e-6 {
            continue;
        }
        let steps = (b - a).ceil().clamp(1., 16384.) as usize;
        for i in 0..=steps {
            let p = subpath.sample((a + (b - a) * i as f64 / steps as f64) / length).point;
            out.0.push(if i == 0 { PathEl::Move(p) } else { PathEl::Line(p) });
        }
    }
}
struct Shape;
/// Whether the paths are listened to: only once its anchors were followed.
#[derive(Default)]
struct Follows(Cell<bool>);
impl Native for Follows {
    dux_engine::renew!();
    fn begin(&self, o: &Obj) {
        item::set_visual(o, &Shape);
        item::watch(o, |o, c| {
            if c == item::Change::Scene && !o.is_complete() && crate::scene::of(o).is_some() {
                resize(o)
            }
        });
    }
    fn append(&self, o: &Obj, _: Slot, p: &Obj) -> bool {
        if !p.is_class(&SHAPE_PATH) {
            return false;
        }
        item::keep(o, p);
        let w = o.downgrade();
        p.on(style::CHANGED_AT_ALL, move |_, _| {
            let Some(o) = w.upgrade() else { return };
            item::update(&o);
            if o.state::<Follows>().is_some_and(|s| s.0.get()) {
                resize(&o)
            }
        });
        true
    }
    fn complete(&self, o: &Obj) {
        self.0.set(true);
        resize(o)
    }
    fn list_changed(&self, o: &Obj, _: Slot) {
        if self.0.get() {
            item::update(o);
            resize(o)
        }
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if s >= shape::RENDERER {
            item::update(o)
        }
    }
    fn read(&self, o: &Obj, s: Slot) -> Value {
        if s == shape::BOUNDS { Value::rect(bounds(o)) } else { Value::Undefined }
    }
}
impl Visual for Shape {
    fn is_odd(&self) -> bool {
        true
    }
    fn contains(&self, o: &Obj, p: Point) -> bool {
        if o.num(shape::CONTAINS) == 0. {
            return item::local_rect(o).contains(p);
        }
        let Some(m) = transform(o).inverse() else { return false };
        let p = m.map(p);
        paths(o).iter().any(|o| {
            let winding = path::bez(&trimmed(o)).winding(kurbo::Point::new(p.x, p.y));
            if rule(o) == FillRule::OddEven { winding % 2 != 0 } else { winding != 0 }
        })
    }
    fn paint(&self, o: &Obj, l: &mut DisplayList) {
        // The curve renderer computes edge coverage even without multisampling.
        let antialias = o.flag(base::ANTIALIASING) || o.num(shape::PREFERRED) == 4.;
        let m = transform(o);
        if m != Affine::IDENTITY {
            l.cmds.push(Cmd::Save { transform: m, opacity: 1. })
        }
        for p in paths(o) {
            let geometry = trimmed(&p);
            let fill = if let Some(source) = p.obj(style::ITEM)
                && p.obj(style::GRADIENT).is_none()
            {
                crate::texture::observe(&source, o);
                let mask = Cmd::from(PathCmd {
                    path: geometry.clone(),
                    fill: Some((Paint::Solid(Color::WHITE), rule(&p))),
                    stroke: None,
                    antialias,
                });
                let transform = fill_matrix(&p);
                let brush = vec![Cmd::Save { transform, opacity: 1. }, Cmd::List(item::tree(&source)), Cmd::Restore];
                let area = geometry.control_box();
                if !area.is_empty() {
                    match crate::composite::compose(vec![mask], brush, "source-in", area) {
                        Ok(cmds) => l.cmds.extend(cmds),
                        Err(e) => o.warn(&e),
                    }
                }
                None
            } else {
                brush(&p, style::FILL, style::GRADIENT).map(|c| (c, rule(&p)))
            };
            let mut s = pen(&p);
            if p.flag(style::COSMETIC) {
                s.width /= m.0[0].max(0.001) * crate::image::scale(o)
            }
            let stroke = brush(&p, style::STROKE, style::PEN).filter(|_| s.width > 0.).map(|c| (c, s));
            if fill.is_some() || stroke.is_some() {
                l.cmds.push(Cmd::from(PathCmd { path: geometry, fill, stroke, antialias }))
            }
        }
        if m != Affine::IDENTITY {
            l.cmds.push(Cmd::Restore)
        }
    }
}
pub fn register(e: &Engine) {
    for c in [&SHAPE, &SHAPE_PATH, &SHAPE_GRADIENT, &LINEAR, &RADIAL, &CONICAL] {
        e.register("QtQuick.Shapes", &[], &[(c.name, c)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::create;
    #[test]
    fn arc_and_gradient() {
        let o = create(
            r#"import QtQuick
import QtQuick.Shapes
Shape{
    width: 40; height: 40
    preferredRendererType: Shape.CurveRenderer
    ShapePath{
        strokeWidth: 3
        strokeStyle: ShapePath.DashLine
        dashPattern: [2,3]
        fillGradient: LinearGradient { x2: 20; GradientStop {color:"red"} GradientStop {position:1;color:"blue"} }
        PathAngleArc {centerX:10;centerY:10;radiusX:8;radiusY:8;sweepAngle:180}
        PathSvg {path:"L 10,10 Z"}
    }
}"#,
        );
        let mut l = DisplayList::default();
        Shape.paint(&o, &mut l);
        let Cmd::Path(cmd) = &l.cmds[0] else { panic!() };
        assert!(cmd.antialias);
        assert!(matches!(cmd.fill, Some((Paint::Linear { .. }, _))));
        assert_eq!(cmd.stroke.as_ref().unwrap().1.dash, [2., 3.]);
        assert!(cmd.path.0.iter().any(|e| matches!(e, PathEl::Cubic(..))));
        let p = paths(&o).remove(0);
        let before = item::tree(&o);
        p.set(style::WIDTH, 2.);
        assert!(!Rc::ptr_eq(&before, &item::tree(&o)));
        // Code takes the path out and puts it back.
        for change in [item::take_data, item::add_data] {
            let before = item::tree(&o);
            change(&o, &p);
            assert!(!Rc::ptr_eq(&before, &item::tree(&o)));
        }
    }

    #[test]
    fn trims_as_qt() {
        fn drawn(data: &str, [start, end, offset]: [f64; 3]) -> Vec<[f64; 4]> {
            let o = create(format!(
                r#"import QtQuick
import QtQuick.Shapes
Shape {{ ShapePath {{
    trim {{ start: {start}; end: {end}; offset: {offset} }}
    PathSvg {{ path: "{data}" }}
}} }}"#
            ));
            let mut lines = Vec::new();
            for e in &trimmed(&paths(&o)[0]).0 {
                match e {
                    PathEl::Move(p) => lines.push([p.x, p.y, p.x, p.y]),
                    PathEl::Line(p) => {
                        let line = lines.last_mut().unwrap();
                        (line[2], line[3]) = (p.x, p.y);
                    }
                    _ => panic!("{e:?}"),
                }
            }
            lines.iter().map(|l| l.map(|n| (n * 1000.).round() / 1000.)).collect()
        }
        let one = "M0,0 L100,0";
        let two = "M0,0 L100,0 M0,20 L100,20";
        let (top, low) = ([0., 0., 100., 0.], [0., 20., 100., 20.]);
        for (data, trim, expected) in [
            (one, [0.5, 1., 0.], vec![[50., 0., 100., 0.]]),
            (one, [0., 0.5, 0.75], vec![[75., 0., 100., 0.], [0., 0., 25., 0.]]),
            (one, [0., 0.5, 0.5], vec![[50., 0., 100., 0.]]),
            (two, [0.25, 1., 0.], vec![[50., 0., 100., 0.], low]),
            (two, [0.25, 0.75, 0.], vec![[50., 0., 100., 0.], [0., 20., 50., 20.]]),
            (two, [0.75, 0.25, 0.], vec![[50., 0., 100., 0.], [0., 20., 50., 20.]]),
            (two, [0., 0.5, 0.75], vec![[50., 20., 100., 20.], [0., 0., 50., 0.]]),
            (two, [-0.25, 0.25, 0.], vec![[0., 0., 50., 0.]]),
            (two, [0.25, 1.75, 0.], vec![[50., 0., 100., 0.], low]),
            (two, [0.25, 1., -0.5], vec![[50., 20., 100., 20.], top]),
            (two, [1., 0.75, 0.5], vec![[50., 0., 100., 0.]]),
            (two, [0., 0.5, 0.], vec![top]),
            (two, [0.5, 1., 0.], vec![low]),
            (two, [0.25, 0.25, 0.], vec![]),
            (two, [2., 3., 0.], vec![]),
        ] {
            assert_eq!(drawn(data, trim), expected, "{data} {trim:?}");
        }
    }
}
