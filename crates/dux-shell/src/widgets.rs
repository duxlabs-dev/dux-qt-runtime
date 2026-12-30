// Ported from dux-qt-runtime (LGPL-3.0-only).
use super::*;
use dux_quick::item::{
    self, Change,
    item::{IMPLICIT_HEIGHT, IMPLICIT_WIDTH},
};
mod decorations;
mod minimap;
const URI: &str = "Quickshell.Widgets";
const PREFIX: &str = "qrc:/quickshell/widgets/";
macro_rules! documents {
    ($($name:literal),*) => {
        const DOCUMENTS: &[(&str, &str)] = &[$(($name, include_str!(concat!("../qml/", $name, ".qml")))),*];
    }
}
documents!(
    "IconImage",
    "WrapperItem",
    "WrapperRectangle",
    "WrapperMouseArea",
    "ClippingRectangle",
    "ClippingWrapperRectangleInternal",
    "ClippingWrapperRectangle"
);

pub fn register(e: &Engine) {
    e.register(URI, &[], &[("TextDecorations", &decorations::DECORATIONS), ("TextMinimap", &minimap::MINIMAP)]);
    e.register(URI, &[], &[("WrapperManager", &WRAPPER), ("MarginWrapperManager", &MARGIN)]);
    e.register(URI, &[], &[("ClipArea", &CLIP)]);
    for (name, source) in DOCUMENTS {
        e.register_embedded(URI, name, &format!("{PREFIX}{name}.qml"), source)
    }
}
class! {
    WRAPPER "WrapperManager", mod wrapper {
        qt: "qs::widgets::WrapperManager";
        state: |_| Rc::new(Manager::default());
        props {
            CHILD "child": Ty::Object("Item"), flag::RESET;
            WRAPPER "wrapper": Ty::Object("Item");
        }
        signals {
            INITIALIZED "initializedChildChanged";
        }
    }
}
class! {
    MARGIN "MarginWrapperManager": WRAPPER, mod margin {
        qt: "qs::widgets::MarginWrapperManager";
        props {
            BASE "margin": Ty::Real;
            EXTRA "extraMargin": Ty::Real;
            TOP "topMargin": Ty::Real, flag::RESET;
            BOTTOM "bottomMargin": Ty::Real, flag::RESET;
            LEFT "leftMargin": Ty::Real, flag::RESET;
            RIGHT "rightMargin": Ty::Real, flag::RESET;
            RESIZE "resizeChild": Ty::Bool => Def::Bool(true);
            WIDTH "implicitWidth": Ty::Real, flag::RESET;
            HEIGHT "implicitHeight": Ty::Real, flag::RESET;
        }
    }
}
class! {
    /// Clips what is in it to the shape of a Rectangle beside it: all of it, or what is within its border. Draws the
    /// Rectangle over that, and fades as one with it.
    CLIP "QQuickClipArea": item::ITEM, mod clip {
        state: |_| Rc::new(ClipArea);
        props {
            SHAPE "shape": Ty::Object("Rectangle");
            WITHIN "withinBorder": Ty::Bool;
        }
    }
}
struct ClipArea;
impl Native for ClipArea {
    fn begin(&self, o: &Obj) {
        item::set_visual(o, &ToShape)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if s == clip::SHAPE
            && let Some(r) = o.obj(s)
        {
            dux_quick::rectangle::clips(&r, o);
        }
        item::update(o)
    }
}
struct ToShape;
impl item::Visual for ToShape {
    fn clip(&self, o: &Obj) -> dux_scene::Clip {
        match o.obj(clip::SHAPE) {
            Some(r) => dux_quick::rectangle::shape(&r, o.flag(clip::WITHIN)),
            None => dux_scene::Clip { rect: item::local_rect(o), radii: [0.; 4] },
        }
    }

    fn wrap(&self, o: &Obj, mut list: dux_scene::DisplayList) -> dux_scene::DisplayList {
        if let Some(r) = o.obj(clip::SHAPE) {
            dux_quick::rectangle::paint(&r, &mut list);
        }
        dux_scene::DisplayList { cmds: vec![dux_scene::Cmd::Group(list.into())] }
    }
}
use margin::*;
#[derive(Default)]
struct Manager {
    busy: Cell<bool>,
    overrides: Cell<[Option<f64>; 6]>,
    watching: RefCell<Vec<(dux_engine::WeakObj, u64)>>,
}
impl Native for Manager {
    fn complete(&self, o: &Obj) {
        if o.obj(wrapper::WRAPPER).is_none() {
            o.set_quiet(wrapper::WRAPPER, o.parent().filter(item::is_item))
        }
        self.attach(o)
    }
    fn filter(&self, _: &Obj, s: Slot, v: Value) -> Option<Value> {
        if !self.busy.get() && ((TOP..=RIGHT).contains(&s) || (WIDTH..=HEIGHT).contains(&s)) {
            let mut a = self.overrides.get();
            a[index(s)] = Some(v.number());
            self.overrides.set(a);
        }
        Some(v)
    }
    fn reset(&self, o: &Obj, s: Slot) -> bool {
        if s == wrapper::CHILD {
            return false;
        }
        let mut a = self.overrides.get();
        a[index(s)] = None;
        self.overrides.set(a);
        self.layout(o);
        true
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if !o.is_complete() || self.busy.get() {
            return;
        }
        if matches!(s, wrapper::CHILD | wrapper::WRAPPER) { self.attach(o) } else { self.layout(o) }
    }
    fn leaving(&self, _: &Obj) {
        item::unwatch_all(self.watching.take());
    }
}
fn index(s: Slot) -> usize {
    if s >= WIDTH { s - WIDTH + 4 } else { s - TOP }
}
impl Manager {
    fn attach(&self, o: &Obj) {
        self.leaving(o);
        let Some(w) = o.obj(wrapper::WRAPPER) else { return };
        let children = item::children(&w);
        let c = o.obj(wrapper::CHILD).or_else(|| children.first().cloned());
        if let Some(child) = &c {
            if child == &w {
                return;
            }
            if item::parent_item(child).as_ref() != Some(&w) {
                item::set_parent_item(child, Some(&w))
            }
            if o.obj(wrapper::CHILD).is_none() {
                o.set_quiet(wrapper::CHILD, child.clone());
                o.announce(wrapper::CHILD)
            }
        }
        for i in std::iter::once(w).chain(c) {
            let weak = o.downgrade();
            let id = item::watch(&i, move |_, change| {
                let Some(o) = weak.upgrade() else { return };
                let m = o.state::<Manager>().unwrap();
                if m.busy.get() {
                    return;
                }
                match change {
                    Change::Geometry(_) | Change::ImplicitHeight | Change::ImplicitWidth => m.layout(&o),
                    Change::Children if o.obj(wrapper::CHILD).is_none() => m.attach(&o),
                    _ => {}
                }
            });
            self.watching.borrow_mut().push((i.downgrade(), id));
        }
        self.layout(o)
    }
    fn layout(&self, o: &Obj) {
        let Some(w) = o.obj(wrapper::WRAPPER) else { return };
        if !o.is_class(&MARGIN) || self.busy.replace(true) {
            return;
        }
        let a = self.overrides.get();
        let [top, bottom, left, right] = std::array::from_fn(|i| a[i].unwrap_or_else(|| o.num(BASE)) + o.num(EXTRA));
        let c = o.obj(wrapper::CHILD);
        let cw = c.as_ref().map_or(0., |c| c.num(IMPLICIT_WIDTH));
        let ch = c.as_ref().map_or(0., |c| c.num(IMPLICIT_HEIGHT));
        let width = a[4].unwrap_or(cw + left + right);
        let height = a[5].unwrap_or(ch + top + bottom);
        o.set_together(&[
            (TOP, top.into()),
            (BOTTOM, bottom.into()),
            (LEFT, left.into()),
            (RIGHT, right.into()),
            (WIDTH, width.into()),
            (HEIGHT, height.into()),
        ]);
        item::set_implicit_size(&w, width, height);
        if let Some(c) = c {
            let r = item::geometry(&w);
            let axis = |size: f64, implicit: f64, start: f64, end: f64| {
                if o.flag(RESIZE) {
                    (start, size - start - end)
                } else {
                    let factor = if start + end == 0. { 0.5 } else { start / (start + end) };
                    (((size - implicit) * factor).round(), implicit)
                }
            };
            let (x, w) = axis(r.w, cw, left, right);
            let (y, h) = axis(r.h, ch, top, bottom);
            item::set_geometry(&c, dux_scene::Rect { x, y, w, h });
        }
        self.busy.set(false)
    }
}
