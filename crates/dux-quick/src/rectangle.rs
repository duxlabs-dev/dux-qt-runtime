use crate::{
    gradient,
    item::{self, ITEM, Visual},
    scene,
};
use dux_engine::{Engine, Native, Obj, Slot, Value, WeakObj, class};
use dux_scene::{Clip, Cmd, Color, DisplayList, Paint, Rect, RectCmd};
use item::item as base;
use std::cell::{Cell, OnceCell};
use std::rc::Rc;

class! {
    pub RECTANGLE "Rectangle": ITEM, mod rect {
        state: |_| Rc::new(Rectangle::default());
        filters: Rectangle;
        props {
            COLOR "color": Ty::Color, flag::RESET => Def::Color(1.,1.,1.,1.);
            GRADIENT "gradient": Ty::Var;
            BORDER "border": Ty::Group(&PEN),flag::CONSTANT|flag::READONLY|flag::INLINE_GROUP;
            RADIUS "radius": Ty::Real;
            TL "topLeftRadius": Ty::Real,flag::RESET | flag::FINAL;
            TR "topRightRadius": Ty::Real,flag::RESET | flag::FINAL;
            BL "bottomLeftRadius": Ty::Real,flag::RESET | flag::FINAL;
            BR "bottomRightRadius": Ty::Real,flag::RESET | flag::FINAL;
        }
    }
}

class! {
    PEN "QQuickPen",mod pen {
        kind: Kind::Abstract("");
        state: |_|Rc::new(Pen::default());
        props {
            WIDTH "width":Ty::Real =>Def::Num(1.);
            COLOR "color":Ty::Color;
            ALIGNED "pixelAligned":Ty::Bool =>Def::Bool(true);
        }
    }
}

// Reading border.width alone must not enable the default black pen.
#[derive(Default)]
struct Pen(Cell<bool>);
impl Native for Pen {
    dux_engine::renew!();

    fn adopted(&self, o: &Obj, parent: &Obj) {
        if let Some(p) = parent.state::<Rectangle>().and_then(|r| r.border.take()) {
            self.0.set(p.enabled);
            o.set_quiet(pen::WIDTH, p.width);
            o.set_quiet(pen::COLOR, p.color);
            o.set_quiet(pen::ALIGNED, p.aligned);
        }
    }

    fn filter(&self, o: &Obj, s: Slot, v: Value) -> Option<Value> {
        if matches!(s, pen::WIDTH | pen::COLOR)
            && !self.0.replace(true)
            && let Some(p) = o.parent()
        {
            redraw(&p)
        }
        Some(v)
    }
    fn changed(&self, o: &Obj, _: Slot, _: &Value) {
        if let Some(p) = o.parent() {
            redraw(&p)
        }
    }
}

fn redraw(o: &Obj) {
    item::update(o);
    if let Some(c) = o.state::<Rectangle>().and_then(|r| r.clipped.get()?.upgrade()) {
        item::update(&c)
    }
}

const CORNERS: [Slot; 4] = [rect::TL, rect::TR, rect::BR, rect::BL];
#[derive(Clone, Copy, PartialEq)]
struct Border {
    width: f64,
    color: Color,
    aligned: bool,
    enabled: bool,
}

impl Default for Border {
    fn default() -> Self {
        Self { width: 1., color: Color::BLACK, aligned: true, enabled: false }
    }
}

#[derive(Default)]
struct Rectangle {
    border: Cell<Option<Border>>,
    explicit: Cell<u8>,
    aa: Cell<bool>,
    connection: Cell<u64>,
    /// What clips to its shape.
    clipped: OnceCell<WeakObj>,
}

impl Rectangle {
    fn inherit(&self, o: &Obj, radius_changed: bool) {
        // A setter sees current storage, not a pending binding's future
        // result. All inherited corners are visible by radiusChanged.
        let radius = o.stored_num(rect::RADIUS);
        let mut changed = 0u8;
        let mut aa = radius > 0.;
        for s in CORNERS {
            let bit = 1 << (s - rect::TL);
            let old = o.stored_num(s);
            if self.explicit.get() & bit != 0 {
                aa |= old > 0.;
            } else if old != radius {
                o.set_quiet(s, radius);
                changed |= bit;
            }
        }
        if !self.aa.get() && o.stored_flag(base::ANTIALIASING) != aa {
            o.set_quiet(base::ANTIALIASING, aa);
            o.announce(base::ANTIALIASING);
        }
        if radius_changed {
            o.announce(rect::RADIUS);
        }
        for s in [rect::TL, rect::TR, rect::BL, rect::BR] {
            if changed & (1 << (s - rect::TL)) != 0 {
                o.announce(s);
            }
        }
    }
}
impl Native for Rectangle {
    fn ignores_declared(&self) -> bool {
        true
    }

    dux_engine::renew!();

    fn init_field(&self, o: &Obj, slot: Slot, field: dux_engine::Atom, value: &Value) -> bool {
        if slot != rect::BORDER {
            return false;
        }
        let mut p = self.border.get().unwrap_or_default();
        match (field.str(), value) {
            ("color", Value::Color(c)) => {
                p.enabled = true;
                p.color = *c;
            }
            ("width", Value::Number(n)) => {
                p.enabled = true;
                p.width = *n;
            }
            ("pixelAligned", Value::Bool(b)) => p.aligned = *b,
            _ => return false,
        }
        if self.border.replace(Some(p)) != Some(p) {
            redraw(o);
        }
        true
    }

    fn begin(&self, o: &Obj) {
        item::set_visual(o, &Draw)
    }
    dux_engine::filter_slots! {
        |self, o, s, v| {
            rect::RADIUS => {
                if let Value::Number(radius) = v
                    && radius != o.stored_num(s)
                {
                    o.set_quiet(s, radius);
                    self.inherit(o, true);
                    redraw(o);
                }
                return None;
            }
            rect::TL..=rect::BR => { self.explicit.set(self.explicit.get() | 1 << (s - rect::TL)); }
            base::ANTIALIASING => { self.aa.set(true); }
            rect::GRADIENT => {
                let wrong = match &v {
                    Value::Null | Value::Undefined => return Some(v),
                    Value::Number(n) if (0.0..1000.0).contains(n) => return Some(v),
                    Value::Number(_) => format!("No such gradient preset '{v}'"),
                    Value::Object(g) if g.is_class(&gradient::GRADIENT) => return Some(v),
                    Value::String(name) => {
                        if let Some(n) =
                            o.engine().native_type(&gradient::GRADIENT).enum_value(dux_engine::Atom::new(name))
                        {
                            return Some(Value::from(n));
                        }
                        format!("No such gradient preset '{name}'")
                    }
                    Value::Object(g) => format!("Can't assign {} to gradient property", g.type_name()),
                    _ => "Unknown gradient type. Expected int, string, or Gradient".into(),
                };
                o.warn(&wrong);
                return None;
            }
        }
    }
    fn reset(&self, o: &Obj, s: Slot) -> bool {
        match s {
            rect::TL..=rect::BR => self.explicit.set(self.explicit.get() & !(1 << (s - rect::TL))),
            base::ANTIALIASING => self.aa.set(false),
            _ => return false,
        }
        self.inherit(o, false);
        redraw(o);
        true
    }
    fn changed(&self, o: &Obj, s: Slot, old: &Value) {
        match s {
            rect::GRADIENT => {
                if let Value::Object(g) = old {
                    g.disconnect(self.connection.take());
                }
                if let Some(g) = o.obj(s) {
                    let w = o.downgrade();
                    self.connection.set(g.on(gradient::gradient::UPDATED, move |_, _| {
                        if let Some(o) = w.upgrade() {
                            redraw(&o)
                        }
                    }));
                }
            }
            rect::TL..=rect::BR => self.inherit(o, false),
            rect::COLOR => {}
            _ => return,
        }
        redraw(o);
    }
}
struct Draw;
/// `width` as a whole number of the window's pixels.
fn whole(o: &Obj, width: f64) -> f64 {
    let scale = scene::of(o).map_or(1., |s| s.scale());
    (width * scale).round() / scale
}
pub(crate) fn rescaled(o: &Obj) {
    if o.is_class(&RECTANGLE) {
        redraw(o)
    }
}
fn border(o: &Obj, r: Rect) -> (f64, Color) {
    let p = if let Some(b) = o.stored_obj(rect::BORDER) {
        Border {
            enabled: b.state::<Pen>().unwrap().0.get(),
            color: b.get(pen::COLOR).as_color().unwrap_or_default(),
            width: b.num(pen::WIDTH),
            aligned: b.flag(pen::ALIGNED),
        }
    } else {
        o.state::<Rectangle>().unwrap().border.get().unwrap_or_default()
    };
    if p.enabled && p.color.a > 0. {
        let w = if p.aligned { whole(o, p.width) } else { p.width };
        return (w.max(0.).min(r.w.min(r.h) / 2.), p.color);
    }
    (0., Color::TRANSPARENT)
}

fn radii(o: &Obj, r: Rect) -> [f64; 4] {
    CORNERS.map(|s| o.num(s).max(0.).min(r.w.min(r.h) / 2.))
}

/// Draws `clip` anew when the shape of a Rectangle changes otherwise than in size.
pub fn clips(o: &Obj, clip: &Obj) {
    if let Some(r) = o.state::<Rectangle>() {
        let _ = r.clipped.set(clip.downgrade());
    }
}

/// The shape of a Rectangle, or what its border leaves of it, for others to clip to.
pub fn shape(o: &Obj, within_border: bool) -> Clip {
    let r = item::local_rect(o);
    let by = if within_border { border(o, r).0 } else { 0. };
    Clip {
        rect: Rect { x: r.x + by, y: r.y + by, w: (r.w - by * 2.).max(0.), h: (r.h - by * 2.).max(0.) },
        radii: radii(o, r).map(|c| (c - by).max(0.)),
    }
}

/// Draws a Rectangle for something else, which [`clips`] to it.
pub fn paint(o: &Obj, list: &mut DisplayList) {
    Draw.paint(o, list)
}

impl Visual for Draw {
    fn paint(&self, o: &Obj, list: &mut DisplayList) {
        let r = item::local_rect(o);
        if r.is_empty() {
            return;
        }
        let (width, color) = border(o, r);
        let fill = gradient::linear(&o.get(rect::GRADIENT), r)
            .unwrap_or_else(|| Paint::Solid(o.get(rect::COLOR).as_color().unwrap_or_default()));
        if width == 0. && matches!(fill,Paint::Solid(c) if c.a==0.) {
            return;
        }
        let radii = radii(o, r);
        list.cmds.push(Cmd::from(RectCmd {
            rect: r,
            radii,
            fill,
            border: width,
            border_color: color,
            antialias: o.flag(base::ANTIALIASING),
        }))
    }
}
pub fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("Rectangle", &RECTANGLE)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::create;
    fn drawn(o: &Obj) -> RectCmd {
        let list = item::tree(o);
        let l = &list;
        let Cmd::Rect(r) = &l.cmds[0] else { panic!() };
        (**r).clone()
    }
    #[test]
    fn draw_a_bound_border_without_materializing_the_group() {
        let o = create(
            "import QtQuick\nRectangle { width:20; height:10; property real v: 1.4; border.width: v; border.pixelAligned: false; border.color: 'red' }",
        );
        assert_eq!(drawn(&o).border, 1.4);
        assert!(!o.has_group(rect::BORDER));
        let b = o.obj(rect::BORDER).unwrap();
        assert_eq!(b.num(pen::WIDTH), 1.4);
        let v = o.ty().slot(dux_engine::Atom::new("v")).unwrap();
        o.set(v, 2.2);
        assert_eq!(drawn(&o).border, 2.2);
        b.assign(pen::WIDTH, 3.0.into()).unwrap();
        o.set(v, 4.);
        assert_eq!(drawn(&o).border, 3.);
    }
    #[test]
    fn border_and_corners() {
        let o = create("import QtQuick\nRectangle{width:20;height:10;color:'transparent';radius:3;topRightRadius:0}");
        let b = o.obj(rect::BORDER).unwrap();
        assert!(item::tree(&o).cmds.is_empty());
        b.set(pen::WIDTH, 1.4);
        let r = drawn(&o);
        assert!(r.antialias);
        assert_eq!(r.radii, [3., 0., 3., 3.]);
        assert_eq!(r.border, 1.);
        b.set(pen::ALIGNED, false);
        assert_eq!(drawn(&o).border, 1.4);
    }
    #[test]
    fn borders_fill_whole_pixels_of_the_window() {
        let o = create(
            "import QtQuick\nItem{width:9;height:9;Rectangle{width:9;height:9;border.width:1.5}Rectangle{width:9;height:9;border.width:1}}",
        );
        let scene = scene::Scene::new(o.engine());
        item::set_parent_item(&o, Some(scene.content()));
        let borders = || item::children(&o).iter().map(|r| drawn(r).border * scene.scale()).collect::<Vec<_>>();
        assert_eq!(borders(), [2., 1.]);
        scene.set_scale(1.25);
        assert_eq!(borders(), [2., 1.]);
        scene.set_scale(1.5);
        assert_eq!(borders(), [2., 2.]);
        scene.set_scale(2.);
        assert_eq!(borders(), [3., 2.]);
    }
    #[test]
    fn sorted_stops_and_updates() {
        let o = create(
            "import QtQuick\nRectangle{width:10;height:5;gradient:Gradient{orientation:Gradient.Horizontal;GradientStop{position:1} GradientStop{position:0}}}",
        );
        let Paint::Linear { to, stops, .. } = drawn(&o).fill else { panic!() };
        assert_eq!(to.x, 10.);
        assert_eq!(stops.0[0].0, 0.);
        let g = o.obj(rect::GRADIENT).unwrap();
        let Value::List(l) = g.get(gradient::gradient::STOPS) else { panic!() };
        l.to_vec()[0].set(gradient::stop::COLOR, Value::Color(Color::WHITE));
        let Paint::Linear { stops, .. } = drawn(&o).fill else { panic!() };
        assert_eq!(stops.0[1].1, Color::WHITE);
    }
}
