// Ported from dux-qt-runtime (LGPL-3.0-only).
use super::*;
use dux_quick::item;
use dux_scene::{Point, Rect};
pub fn register(e: &Engine) {
    e.register(
        "Quickshell",
        &[],
        &[
            ("Edges", &EDGES),
            ("RegionShape", &SHAPE),
            ("Intersection", &INTERSECTION),
            ("Region", &REGION),
            ("PopupAnchor", &ANCHOR),
            ("PopupAdjustment", &ADJUST),
            ("TransformWatcher", &TRANSFORM),
            ("QsMenuOpener", &OPENER),
            ("QsMenuAnchor", &MENU),
            ("QsMenuHandle", &HANDLE),
            ("QsMenuEntry", &ENTRY),
            ("QsMenuButtonType", &BUTTON),
            ("ColorQuantizer", &QUANTIZER),
        ],
    )
}
class! {
    EDGES "Edges", mod edges {
        qt: "Margins";
        kind: Kind::Abstract("enum");
        enums {
            "Enum" { None = 0, Top = 1, Left = 2, Right = 4, Bottom = 8 }
        }
    }
}
class! {
    SHAPE "RegionShape", mod shape {
        kind: Kind::Abstract("enum");
        enums {
            "Enum" { Rect = 0, Ellipse = 1 }
        }
    }
}
class! {
    INTERSECTION "Intersection", mod intersection {
        kind: Kind::Abstract("enum");
        enums {
            "Enum" { Combine = 0, Subtract = 1, Intersect = 2, Xor = 3 }
        }
    }
}
class! {
    pub(super) REGION "Region", mod region {
        qt: "PendingRegion";
        state: |_| Rc::new(crate::region::Region::default());
        default: "regions";
        props {
            SHAPE "shape": Ty::Enum("Enum");
            INTERSECTION "intersection": Ty::Enum("Enum");
            ITEM "item": Ty::Object("Item");
            X "x": Ty::Int;
            Y "y": Ty::Int;
            WIDTH "width": Ty::Int;
            HEIGHT "height": Ty::Int;
            RADIUS "radius": Ty::Real;
            TL "topLeftRadius": Ty::Real, flag::RESET;
            TR "topRightRadius": Ty::Real, flag::RESET;
            BL "bottomLeftRadius": Ty::Real, flag::RESET;
            BR "bottomRightRadius": Ty::Real, flag::RESET;
            MARGIN "margin": Ty::Int;
            REGIONS "regions": Ty::List("Region");
        }
        signals {
            CHANGED "changed";
        }
    }
}
class! {
    ADJUST "PopupAdjustment", mod adjust {
        kind: Kind::Abstract("enum");
        enums {
            "Enum" { None = 0, SlideX = 1, SlideY = 2, Slide = 3, FlipX = 4, FlipY = 8, Flip = 12, ResizeX = 16, ResizeY = 32, Resize = 48, All = 63 }
        }
    }
}
class! {
    pub(super) ANCHOR "PopupAnchor", mod anchor {
        qt: "PopupAnchor";
        state: |_| Rc::new(Anchor::default());
        props {
            WINDOW "window": Ty::Object("");
            ITEM "item": Ty::Object("Item");
            RECT "rect": Ty::Group(&BOX), flag::RESET;
            MARGINS "margins": Ty::Group(&MARGINS);
            EDGES "edges": Ty::Int => Def::Num(3.);
            GRAVITY "gravity": Ty::Int => Def::Num(12.);
            ADJUST "adjustment": Ty::Int => Def::Num(3.);
        }
        signals {
            UPDATED "anchoring";
        }
        methods {
            "updateAnchor" => |o, _| {
                o.emit(anchor::UPDATED, &[]);
                Ok(Value::Undefined)
            };
        }
    }
}
class! {
    TRANSFORM "TransformWatcher", mod transform {
        qt: "TransformWatcher";
        state: |_| Rc::new(Watch::default());
        props {
            A "a": Ty::Object("Item");
            B "b": Ty::Object("Item");
            COMMON "commonParent": Ty::Object("Item");
            TRANSFORM "transform": Ty::Object(""), flag::READONLY;
        }
    }
}
#[derive(Default)]
struct Watch(RefCell<Vec<(dux_engine::WeakObj, u64)>>);
impl Native for Watch {
    fn leaving(&self, _: &Obj) {
        item::unwatch_all(self.0.take());
    }
    fn changed(&self, o: &Obj, _: Slot, _: &Value) {
        self.leaving(o);
        let mut seen = std::collections::HashSet::new();
        for s in [transform::A, transform::B] {
            let mut p = o.obj(s);
            while let Some(i) = p {
                if !seen.insert(i.id()) {
                    break;
                }
                let w = o.downgrade();
                let id = item::watch(&i, move |_, _| {
                    if let Some(o) = w.upgrade() {
                        o.announce(transform::TRANSFORM)
                    }
                });
                self.0.borrow_mut().push((i.downgrade(), id));
                p = item::parent_item(&i);
            }
        }
        o.announce(transform::TRANSFORM)
    }
}
class! {
    pub(super) ATTACHED "QsWindowAttached", mod attached {
        state: |_| Rc::new(Attached::default());
        props {
            WINDOW "window": Ty::Object(""), flag::COMPUTED | flag::READONLY;
            CONTENT "contentItem": Ty::Object("Item"), flag::COMPUTED | flag::READONLY;
        }
        methods {
            "itemPosition" => |_, a| mapped(a, false);
            "itemRect" => |_, a| mapped(a, true);
            "mapFromItem" => |_, a| mapped(a, a.len() == 5 || matches!(a.get(1), Some(Value::Rect(_))));
        }
    }
}
#[derive(Default)]
struct Attached(Cell<bool>);
impl Attached {
    fn follow(&self, o: &Obj, item: &Obj) {
        if self.0.replace(true) {
            return;
        }
        let me = o.downgrade();
        item::watch(item, move |_, change| {
            if change == item::Change::Scene
                && let Some(o) = me.upgrade()
            {
                o.announce(attached::WINDOW);
                o.announce(attached::CONTENT)
            }
        });
    }
}
impl Native for Attached {
    fn read(&self, o: &Obj, s: Slot) -> Value {
        let mut p = o.parent();
        while let Some(i) = p {
            let i = if item::is_item(&i) {
                self.follow(o, &i);
                match dux_quick::scene::of(&i).and_then(|s| s.owner()) {
                    Some(window) => window,
                    None => return Value::Null,
                }
            } else {
                i
            };
            if i.is_class(&window::WINDOW) || i.ty().class.is_named("Window") {
                return if s == attached::WINDOW {
                    i.into()
                } else {
                    i.get_named("contentItem").unwrap_or(Value::Null)
                };
            }
            p = i.parent()
        }
        Value::Null
    }
}
pub(super) fn mapped(a: &[Value], rect: bool) -> Result<Value, Error> {
    let i = arg(a, 0).as_object().filter(|i| i.is_class(&item::ITEM)).ok_or_else(|| Error::new("expected Item"))?;
    let map = item::to_scene(&i);
    let n = |j| a.get(j).map_or(0., Value::number);
    if rect {
        let r = match arg(a, 1) {
            Value::Rect(r) => *r,
            _ => Rect {
                x: n(1),
                y: n(2),
                w: if a.len() == 1 { i.get_named("width").unwrap().number() } else { n(3) },
                h: if a.len() == 1 { i.get_named("height").unwrap().number() } else { n(4) },
            },
        };
        Ok(map.map_rect(r).into())
    } else {
        Ok(map
            .map(match arg(a, 1) {
                Value::Point(p) => p,
                _ => Point { x: n(1), y: n(2) },
            })
            .into())
    }
}
class! {
    BUTTON "QsMenuButtonType", mod button {
        qt: "qs::menu::QsMenuButtonType";
        kind: Kind::Singleton;
        methods {
            "toString" => |_, a| {
                Ok(["None", "CheckBox", "RadioButton"]
                    .get(arg(a, 0).number() as i32 as usize)
                    .copied()
                    .unwrap_or("Invalid button type")
                    .into())
            };
        }
        enums {
            "Enum" { None = 0, CheckBox = 1, RadioButton = 2 }
        }
    }
}
class! {
    pub(super) HANDLE "QsMenuHandle", mod handle {
        qt: "qs::menu::QsMenuHandle";
        kind: Kind::Abstract("service handle");
        signals {
            MENU "menuChanged";
        }
    }
}
class! {
    pub(super) ENTRY "QsMenuEntry": HANDLE, mod entry {
        qt: "qs::menu::QsMenuEntry";
        kind: Kind::Abstract("menu entry");
        state: |_| Rc::new(tray::Entry::default());
        props {
            SEP "isSeparator": Ty::Bool;
            ENABLED "enabled": Ty::Bool;
            TEXT "text": Ty::String;
            ICON "icon": Ty::String;
            TYPE "buttonType": Ty::Int;
            CHECK "checkState": Ty::Int;
            CHILDREN "hasChildren": Ty::Bool;
        }
        signals {
            TRIGGERED "triggered";
            OPEN "opened";
            CLOSE "closed";
        }
        methods {
            "updateLayout" => tray::update_layout;
            "display" => tray::display;
        }
    }
}
class! {
    pub(super) OPENER "QsMenuOpener", mod opener {
        qt: "qs::menu::QsMenuOpener";
        state: |_| Rc::new(tray::View::default());
        props {
            MENU "menu": Ty::Object("");
            CHILDREN "children": Ty::Object("ObjectModel"), flag::READONLY;
        }
    }
}
class! {
    pub(super) MENU "QsMenuAnchor", mod menu {
        qt: "qs::menu::QsMenuAnchor";
        state: |_| Rc::new(tray::View::default());
        props {
            ANCHOR "anchor": Ty::Group(&ANCHOR);
            MENU "menu": Ty::Object("");
            VISIBLE "visible": Ty::Bool, flag::READONLY;
        }
        signals {
            OPEN "opened";
            CLOSE "closed";
        }
        methods {
            "open" => tray::open;
            "close" => tray::close;
        }
    }
}
class! {
    QUANTIZER "ColorQuantizer", mod quant {
        qt: "ColorQuantizer";
        state: |_| Rc::new(Quant::default());
        props {
            COLORS "colors": Ty::Array, flag::READONLY;
            SOURCE "source": Ty::Url;
            DEPTH "depth": Ty::Real;
            RECT "imageRect": Ty::Rect, flag::RESET;
            SIZE "rescaleSize": Ty::Real;
        }
    }
}
#[derive(Default)]
struct Quant(Cell<u64>);
impl Native for Quant {
    fn complete(&self, o: &Obj) {
        self.changed(o, quant::SOURCE, &Value::Undefined)
    }
    fn filter(&self, _: &Obj, s: Slot, v: Value) -> Option<Value> {
        match v {
            Value::Rect(r) if s == quant::RECT => {
                Some(dux_scene::Rect::new(r.x.round(), r.y.round(), r.w.round(), r.h.round()).into())
            }
            v => Some(v),
        }
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        use dux_services::quantizer::*;
        if s == quant::COLORS || !o.is_complete() {
            return;
        }
        let id = self.0.get() + 1;
        self.0.set(id);
        let src = o.get(quant::SOURCE).text();
        if src.is_empty() {
            o.set(quant::COLORS, Vec::<Value>::new());
            return;
        }
        let r = Request {
            source: dux_quick::file_of(&src).unwrap_or_default(),
            depth: o.num(quant::DEPTH),
            rescale_size: o.num(quant::SIZE) as u32,
            image_rect: match o.get(quant::RECT) {
                Value::Rect(r) if r.w > 0. && r.h > 0. => {
                    Some(Rect { x: r.x as i32, y: r.y as i32, width: r.w as i32, height: r.h as i32 })
                }
                _ => None,
            },
        };
        let target = events::target(o);
        let work = std::thread::Builder::new().name("color-quantizer".into()).spawn(move || {
            let colors = dux_quick::read_regular(&r.source)
                .and_then(|bytes| {
                    let mut reader = image::ImageReader::new(std::io::Cursor::new(&bytes[..]));
                    if let Ok(format) = image::ImageFormat::from_path(&r.source) {
                        reader.set_format(format);
                    }
                    reader.with_guessed_format()?.decode().map_err(std::io::Error::other)
                })
                .ok()
                .and_then(|im| {
                    quantize(
                        Image {
                            width: im.width(),
                            height: im.height(),
                            pixels: im.into_rgba8().pixels().map(|p| p.0).collect(),
                        },
                        &r,
                    )
                });
            target.post(move |o| {
                if o.state::<Quant>().unwrap().0.get() == id {
                    let colors = colors.unwrap_or_else(|| {
                        o.warn(&format!("Failed to load image from {:?}", o.get(quant::SOURCE).text()));
                        Vec::new()
                    });
                    o.set(
                        quant::COLORS,
                        colors
                            .iter()
                            .map(|c| Value::from(dux_scene::Color::from_u8(c.r, c.g, c.b, c.a)))
                            .collect::<Vec<_>>(),
                    )
                }
            });
        });
        if let Err(e) = work {
            o.warn(&format!("Colors are not quantized: {e}"))
        }
    }
}

class! {
    pub(super) BOX "Box", mod area {
        state: |_| Rc::new(BoxState);
        absent: ["objectName"];
        props {
            X "x": Ty::Int;
            Y "y": Ty::Int;
            W "w": Ty::Int;
            H "h": Ty::Int;
            WIDTH "width": Ty::Int;
            HEIGHT "height": Ty::Int;
        }
    }
}
class! {
    pub(super) MARGINS "Margins", mod margins {
        state: |_| Rc::new(BoxState);
        absent: ["objectName"];
        props {
            LEFT "left": Ty::Int;
            RIGHT "right": Ty::Int;
            TOP "top": Ty::Int;
            BOTTOM "bottom": Ty::Int;
        }
    }
}
struct BoxState;
impl Native for BoxState {
    fn printed(&self, o: &Obj) -> Option<String> {
        let class = o.ty().class;
        let first = class.first_slot();
        let values = (first..first + class.props.len()).map(|slot| o.get(slot).to_string()).collect::<Vec<_>>();
        Some(format!("{}({})", class.name, values.join(", ")))
    }

    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if o.is_class(&BOX) {
            use area::*;
            let other = match s {
                W => Some(WIDTH),
                H => Some(HEIGHT),
                WIDTH => Some(W),
                HEIGHT => Some(H),
                _ => None,
            };
            if let Some(other) = other {
                o.set_quiet(other, o.num(s));
                o.announce(other);
            }
            if let Some(p) = o.parent() {
                p.announce(anchor::RECT);
            }
        }
        if let Some(p) = o.parent()
            && p.is_class(&ANCHOR)
        {
            p.emit(anchor::UPDATED, &[])
        }
    }
}
#[derive(Default)]
struct Anchor(RefCell<Option<(dux_engine::WeakObj, u64)>>);
impl Anchor {
    /// The item's window is the anchor's, also when the item gets it later.
    fn follow(&self, o: &Obj, item: Option<Obj>) {
        item::unwatch_all(self.0.take());
        let Some(i) = item else { return };
        let me = o.downgrade();
        let id = item::watch(&i, move |i, change| {
            if change == item::Change::Scene
                && let Some(o) = me.upgrade()
            {
                take_window(&o, i)
            }
        });
        self.0.replace(Some((i.downgrade(), id)));
        take_window(o, &i)
    }
}
fn take_window(o: &Obj, item: &Obj) {
    o.set(anchor::WINDOW, item.attached(&ATTACHED).get(attached::WINDOW))
}
fn set_rect(o: &Obj, r: Rect, notify: bool) {
    use area::*;
    let Some(rect) = o.group(anchor::RECT) else { return };
    // Box exposes both spellings. Readers of xChanged already see the new dimensions.
    let mut changed = Vec::new();
    for (field, n) in [(X, r.x), (Y, r.y), (W, r.w), (H, r.h), (WIDTH, r.w), (HEIGHT, r.h)] {
        if rect.num(field) != n.trunc() {
            rect.set_quiet(field, n.trunc());
            changed.push(field);
        }
    }
    if !changed.is_empty() {
        for field in changed {
            rect.announce(field);
        }
        if notify {
            o.announce(anchor::RECT);
        }
        o.emit(anchor::UPDATED, &[]);
    }
}
impl Native for Anchor {
    fn leaving(&self, o: &Obj) {
        self.follow(o, None)
    }
    fn write_group(&self, o: &Obj, slot: Slot, value: &Value) -> bool {
        let (anchor::RECT, Value::Rect(r)) = (slot, value) else { return false };
        set_rect(o, **r, true);
        true
    }
    fn reset(&self, o: &Obj, slot: Slot) -> bool {
        if slot != anchor::RECT {
            return false;
        }
        set_rect(o, Rect::default(), false);
        true
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if s == anchor::ITEM {
            self.follow(o, o.obj(s))
        }
        o.emit(anchor::UPDATED, &[])
    }
}
pub fn popup_anchor(o: &Obj) -> dux_scene::PopupAnchor {
    let r = o.group(anchor::RECT).unwrap();
    let mut rect = Rect { x: r.num(area::X), y: r.num(area::Y), w: r.num(area::W), h: r.num(area::H) };
    let item = o.obj(anchor::ITEM);
    if rect.is_empty()
        && let Some(i) = &item
    {
        rect = item::local_rect(i)
    }
    let m = o.group(anchor::MARGINS).unwrap();
    rect.x += m.num(margins::LEFT);
    rect.y += m.num(margins::TOP);
    rect.w -= m.num(margins::LEFT) + m.num(margins::RIGHT);
    rect.h -= m.num(margins::TOP) + m.num(margins::BOTTOM);
    if let Some(i) = item {
        rect = item::to_scene(&i).map_rect(rect)
    }
    rect.w = rect.w.max(1.);
    rect.h = rect.h.max(1.);
    dux_scene::PopupAnchor {
        rect,
        edges: o.num(anchor::EDGES) as u32,
        gravity: o.num(anchor::GRAVITY) as u32,
        adjustment: o.num(anchor::ADJUST) as u32,
    }
}
