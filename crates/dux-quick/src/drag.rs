//! `Drag` and `DropArea`: things dragged over items, from elsewhere or by an item of their own.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use dux_engine::suspend::Suspended;
use dux_engine::{Engine, Error, Native, Obj, SigId, Slot, Value, WeakObj, builtin::QT_OBJECT, class};
use dux_scene::{DragSpec, DropEvent, Modifiers, Point, Window};

use crate::host::platform;
use crate::image;
use crate::item::{self, Change, ITEM, is_item, item as i};
use crate::pointer::to_local;
use crate::scene::{self, Input, Scene, input, station};

type R = Result<Value, Error>;

const COPY: u32 = 1;
const MOVE: u32 = 2;
const LINK: u32 = 4;
const ALL_ACTIONS: u32 = 7;
const AUTOMATIC: f64 = 1.0;

const TEXT: &str = "text/plain";
const HTML: &str = "text/html";
const URLS: &str = "text/uri-list";
const COLOR: &str = "application/x-color";

class! {
    pub DRAG "Drag": QT_OBJECT, mod drag {
        kind: Kind::Abstract("Drag is only available via attached properties");
        state: |_| Rc::new(Dragging::default());
        attached: DRAG;
        props {
            ACTIVE "active": Ty::Bool, flag::FINAL;
            SOURCE "source": Ty::Object(""), flag::RESET | flag::COMPUTED;
            TARGET "target": Ty::Object(""), flag::READONLY | flag::FINAL;
            HOT_SPOT "hotSpot": Ty::Point;
            IMAGE_SOURCE "imageSource": Ty::Url;
            IMAGE_SOURCE_SIZE "imageSourceSize": Ty::IntSize;
            KEYS "keys": Ty::Array;
            MIME_DATA "mimeData": Ty::Var;
            SUPPORTED_ACTIONS "supportedActions": Ty::Enum("DropAction") => Def::Num(7.0);
            PROPOSED_ACTION "proposedAction": Ty::Enum("DropAction") => Def::Num(2.0);
            DRAG_TYPE "dragType": Ty::Enum("DragType") => Def::Num(2.0);
        }
        signals {
            DRAG_STARTED "dragStarted";
            DRAG_FINISHED "dragFinished"("dropAction");
        }
        methods {
            "start" => |d, a| {
                state(d).actions.set(a.first().map(|v| v.number() as u32));
                d.set(drag::ACTIVE, true);
                Ok(Value::Undefined)
            };
            "startDrag" => |d, a| start_outside(d, a.first().map(|v| v.number() as u32));
            "cancel()" => |d, _| {
                cancel(d);
                Ok(Value::Undefined)
            };
            "drop()" => |d, _| Ok(Value::Number(f64::from(drop_it(d))));
        }
        enums {
            "DragType" { None = 0, Automatic = 1, Internal = 2 }
            "Axis" { XAxis = 1, YAxis = 2, XAndYAxis = 3, XandYAxis = 3 }
        }
    }
}

class! {
    pub DROP_AREA "DropArea": ITEM, mod area {
        state: |_| Rc::new(Area);
        props {
            CONTAINS_DRAG "containsDrag": Ty::Bool, flag::READONLY;
            KEYS "keys": Ty::Array;
            DRAG "drag": Ty::Group(&OVER), flag::READONLY | flag::CONSTANT;
        }
        signals {
            ENTERED "entered"("drag");
            EXITED "exited";
            POSITION_CHANGED "positionChanged"("drag");
            DROPPED "dropped"("drop");
            // Qt declares it and never gives it: `drag.source` has one of its own.
            SOURCE_CHANGED "sourceChanged";
        }
    }
}

class! {
    OVER "QQuickDropAreaDrag": QT_OBJECT, mod over {
        kind: Kind::Abstract("");
        props {
            X "x": Ty::Real, flag::READONLY | flag::FINAL;
            Y "y": Ty::Real, flag::READONLY | flag::FINAL;
            SOURCE "source": Ty::Object(""), flag::READONLY | flag::FINAL;
        }
    }
}

class! {
    pub DRAG_EVENT "DragEvent": QT_OBJECT, mod event {
        kind: Kind::Abstract("DragEvent is only meant to be created by DropArea");
        state: |_| Rc::new(Happening::default());
        props {
            X "x": Ty::Real, flag::READONLY | flag::FINAL;
            Y "y": Ty::Real, flag::READONLY | flag::FINAL;
            SOURCE "source": Ty::Object(""), flag::READONLY | flag::FINAL;
            KEYS "keys": Ty::Array, flag::READONLY | flag::FINAL;
            SUPPORTED_ACTIONS "supportedActions": Ty::Enum("DropAction"), flag::READONLY | flag::FINAL;
            PROPOSED_ACTION "proposedAction": Ty::Enum("DropAction"), flag::READONLY | flag::FINAL;
            ACTION "action": Ty::Enum("DropAction"), flag::RESET | flag::FINAL;
            ACCEPTED "accepted": Ty::Bool, flag::FINAL;
            HAS_COLOR "hasColor": Ty::Bool, flag::READONLY | flag::COMPUTED | flag::FINAL;
            HAS_HTML "hasHtml": Ty::Bool, flag::READONLY | flag::COMPUTED | flag::FINAL;
            HAS_TEXT "hasText": Ty::Bool, flag::READONLY | flag::COMPUTED | flag::FINAL;
            HAS_URLS "hasUrls": Ty::Bool, flag::READONLY | flag::COMPUTED | flag::FINAL;
            COLOR_DATA "colorData": Ty::Var, flag::READONLY | flag::COMPUTED | flag::FINAL;
            HTML_DATA "html": Ty::String, flag::READONLY | flag::COMPUTED | flag::FINAL;
            TEXT_DATA "text": Ty::String, flag::READONLY | flag::COMPUTED | flag::FINAL;
            URLS_DATA "urls": Ty::Array, flag::READONLY | flag::COMPUTED | flag::FINAL;
            FORMATS "formats": Ty::Array, flag::READONLY | flag::COMPUTED | flag::FINAL;
        }
        methods {
            "getDataAsString(QString)" => |o, a| Ok(carried(o).text(&a.first().map(|v| v.text().to_string()).unwrap_or_default()).into());
            "getDataAsArrayBuffer(QString)" => |o, a| {
                let name = a.first().map(|v| v.text().to_string()).unwrap_or_default();
                Ok(o.engine().js().array_buffer(&carried(o).bytes(&name)))
            };
            "acceptProposedAction()" => |o, _| accept(o, Some(o.num(event::PROPOSED_ACTION)));
            "accept(Qt::DropAction)()" => |o, a| accept(o, a.first().map(Value::number));
        }
    }
}

// What is dragged

/// A drag, wherever it is over at the moment.
#[derive(Default)]
struct Carried {
    source: WeakObj,
    keys: Vec<String>,
    formats: Vec<String>,
    /// From elsewhere it comes with the drop.
    data: Vec<(String, Vec<u8>)>,
    supported: Cell<u32>,
    proposed: Cell<u32>,
}

impl Carried {
    fn has(&self, format: &str) -> bool {
        // `text/plain;charset=utf-8` is text as well.
        self.formats.iter().any(|f| f.split(';').next() == Some(format))
    }

    fn bytes(&self, format: &str) -> Vec<u8> {
        let exact = self.data.iter().find(|(f, _)| f == format);
        let near = || self.data.iter().find(|(f, _)| f.split(';').next() == Some(format));
        match exact.or_else(near) {
            Some((_, d)) => d.clone(),
            None if format == TEXT => self.urls_as_text().into_bytes(),
            None => Vec::new(),
        }
    }

    fn text(&self, format: &str) -> String {
        String::from_utf8_lossy(&self.bytes(format)).into_owned()
    }

    fn urls_as_text(&self) -> String {
        match &self.urls()[..] {
            [one] => one.text().to_string(),
            all => all.iter().map(|u| format!("{u}\n")).collect(),
        }
    }

    fn urls(&self) -> Vec<Value> {
        let list = self.text(URLS);
        let lines = list.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
        lines.map(|l| Value::Url(l.into())).collect()
    }
}

/// Of a `DragEvent`.
#[derive(Default)]
struct Happening(RefCell<Rc<Carried>>);

fn carried(e: &Obj) -> Rc<Carried> {
    e.state::<Happening>().expect("only drag events carry data").0.borrow().clone()
}

impl Native for Happening {
    fn read(&self, o: &Obj, slot: Slot) -> Value {
        let c = carried(o);
        match slot {
            event::HAS_COLOR => c.has(COLOR).into(),
            event::HAS_HTML => c.has(HTML).into(),
            event::HAS_TEXT => (c.has(TEXT) || c.has(URLS)).into(),
            event::HAS_URLS => c.has(URLS).into(),
            event::HTML_DATA => c.text(HTML).into(),
            event::TEXT_DATA => c.text(TEXT).into(),
            event::URLS_DATA => Value::from(c.urls()),
            event::FORMATS => strings(&c.formats),
            _ => Value::Undefined,
        }
    }

    fn reset(&self, o: &Obj, slot: Slot) -> bool {
        if slot != event::ACTION {
            return false;
        }
        o.set(slot, o.num(event::PROPOSED_ACTION));
        true
    }
}

fn strings(all: &[String]) -> Value {
    Value::from(all.iter().map(Value::str).collect::<Vec<_>>())
}

fn accept(e: &Obj, action: Option<f64>) -> R {
    if let Some(a) = action {
        e.set(event::ACTION, a);
    }
    e.set(event::ACCEPTED, true);
    Ok(Value::Undefined)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Enter,
    Move,
    Leave,
    Drop,
}

/// What an item under a drag gets.
pub struct DragMove {
    phase: Phase,
    scene: Point,
    drag: Rc<Carried>,
    /// The item's answer.
    action: Cell<u32>,
}

impl DragMove {
    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn at(&self, o: &Obj) -> Point {
        to_local(o, self.scene)
    }

    /// What the source allows, as `Qt.DropActions`.
    pub fn supported(&self) -> u32 {
        self.drag.supported.get()
    }

    pub fn proposed(&self) -> u32 {
        self.drag.proposed.get()
    }

    /// What is in it. An item dragged inside the window has the `mimeData` of its `Drag`.
    pub fn content(&self) -> Content {
        if !self.drag.formats.is_empty() {
            return Content(self.drag.clone());
        }
        let source = self.drag.source.upgrade();
        let data = source.and_then(|o| o.attached_if(&DRAG)).map(|d| mime_data(&d)).unwrap_or_default();
        let formats = data.iter().map(|(format, _)| format.clone()).collect();
        Content(Rc::new(Carried { data, formats, ..Carried::default() }))
    }

    /// Takes it, for this `Qt.DropAction`.
    pub fn take(&self, action: u32) {
        self.action.set(action);
    }
}

pub struct Content(Rc<Carried>);

impl Content {
    pub fn has_text(&self) -> bool {
        self.0.has(TEXT)
    }

    pub fn has_files(&self) -> bool {
        self.0.has(URLS)
    }

    /// `None` until the drop for what comes from another app.
    pub fn files(&self) -> Option<Vec<PathBuf>> {
        let paths = self.0.urls().into_iter().filter_map(|url| crate::decode::path(&url.text()).ok());
        (!self.0.data.is_empty()).then(|| paths.collect())
    }

    pub fn text(&self) -> String {
        self.0.text(TEXT)
    }
}

/// The item a drag is over.
#[derive(Default)]
struct Hovering {
    target: RefCell<WeakObj>,
    at: Cell<Point>,
    /// The next move counts although the place is the same.
    restless: Cell<bool>,
    /// The `Qt.DropAction` of the last answer.
    answer: Cell<u32>,
}

impl Hovering {
    fn target(&self) -> Option<Obj> {
        self.target.borrow().upgrade().filter(|o| !o.is_destroyed())
    }

    fn send(&self, o: &Obj, phase: Phase, scene: Point, drag: &Rc<Carried>) -> bool {
        let e = DragMove { phase, scene, drag: drag.clone(), action: Cell::new(0) };
        let used = input(o).is_some_and(|i| i.drag(o, &e));
        self.answer.set(if used { e.action.get() } else { 0 });
        used
    }

    /// Whether an item takes the drag here.
    fn go(&self, s: &Scene, at: Point, drag: &Rc<Carried>) -> bool {
        let old = self.target();
        let mut under = Vec::new();
        let (top, place) = crate::pointer::top(s, at);
        drop_items(top, place, &mut under);
        under.retain(|o| Self::matches(o, drag));
        let restless = self.restless.take();
        let moved = self.at.replace(at) != at || restless;
        if let Some(o) = old.filter(|o| under.first() == Some(o)) {
            if moved {
                self.send(&o, Phase::Move, at, drag);
            }
            return true;
        }
        self.leave(drag);
        let new = under.into_iter().find(|o| self.send(o, Phase::Enter, at, drag));
        *self.target.borrow_mut() = weak(new.clone());
        new.is_some()
    }

    fn matches(o: &Obj, drag: &Carried) -> bool {
        if !o.is_class(&DROP_AREA) {
            return true;
        }
        let wanted = texts(&o.get(area::KEYS));
        wanted.is_empty() || wanted.iter().any(|k| drag.keys.contains(k))
    }

    fn leave(&self, drag: &Rc<Carried>) {
        if let Some(o) = self.target.take().upgrade() {
            self.send(&o, Phase::Leave, self.at.get(), drag);
        }
    }

    fn let_fall(&self, drag: &Rc<Carried>) -> u32 {
        let Some(o) = self.target() else { return 0 };
        self.target.take();
        self.send(&o, Phase::Drop, self.at.get(), drag);
        self.answer.get()
    }
}

/// Collects the items under a point that take drops, the topmost first. `true` when nothing behind this one does.
fn drop_items(o: &Obj, p: Point, out: &mut Vec<Obj>) -> bool {
    if !o.flag(i::VISIBLE) || !o.flag(i::ENABLED) {
        return false;
    }
    let shields = station(o).shields.get();
    if o.flag(i::CLIP) && !item::touches(o, p) {
        return shields;
    }
    for c in item::stacked(o).into_iter().rev() {
        if let Some(m) = item::to_parent(&c).inverse()
            && drop_items(&c, m.map(p), out)
        {
            return true;
        }
    }
    if station(o).drops.get() && item::contains(o, p) {
        out.push(o.clone());
    }
    shields
}

// Drop areas

struct Area;

impl Native for Area {
    fn begin(&self, o: &Obj) {
        scene::set_input(o, &Area);
        scene::set_drops(o, true);
    }
}

fn event_of(o: &Obj, e: &DragMove) -> Obj {
    let ev = Obj::of(o.engine(), &DRAG_EVENT);
    let (at, d) = (to_local(o, e.scene), &e.drag);
    ev.set_quiet(event::X, at.x);
    ev.set_quiet(event::Y, at.y);
    ev.set_quiet(event::SOURCE, Value::object(d.source.upgrade()));
    ev.set_quiet(event::KEYS, strings(&d.keys));
    ev.set_quiet(event::SUPPORTED_ACTIONS, f64::from(d.supported.get()));
    ev.set_quiet(event::PROPOSED_ACTION, f64::from(d.proposed.get()));
    ev.set_quiet(event::ACTION, f64::from(d.proposed.get()));
    *ev.state::<Happening>().expect("it is one").0.borrow_mut() = d.clone();
    ev
}

fn note(o: &Obj, e: &DragMove) {
    if let Some(g) = o.group(area::DRAG) {
        let at = to_local(o, e.scene);
        g.set_together(&[
            (over::X, at.x.into()),
            (over::Y, at.y.into()),
            (over::SOURCE, Value::object(e.drag.source.upgrade())),
        ]);
    }
}

impl Input for Area {
    fn drag(&self, o: &Obj, e: &DragMove) -> bool {
        let tell = |signal: SigId, accepted: bool| {
            let ev = event_of(o, e);
            ev.set_quiet(event::ACCEPTED, accepted);
            o.emit(signal, &[Value::Object(ev.clone())]);
            e.action.set(ev.num(event::ACTION) as u32);
            ev
        };
        match e.phase {
            Phase::Enter => {
                if !tell(area::ENTERED, true).flag(event::ACCEPTED) || o.is_destroyed() {
                    return false;
                }
                note(o, e);
                o.set(area::CONTAINS_DRAG, true);
                true
            }
            Phase::Move => {
                note(o, e);
                tell(area::POSITION_CHANGED, true).flag(event::ACCEPTED)
            }
            Phase::Leave => {
                o.emit(area::EXITED, &[]);
                forget(o);
                false
            }
            Phase::Drop => {
                let ev = tell(area::DROPPED, false);
                forget(o);
                ev.flag(event::ACCEPTED)
            }
        }
    }
}

fn forget(o: &Obj) {
    if o.is_destroyed() {
        return;
    }
    o.set(area::CONTAINS_DRAG, false);
    if let Some(g) = o.group(area::DRAG) {
        g.set(over::SOURCE, Value::Null);
    }
}

// Items that are dragged

#[derive(Default)]
struct Dragging {
    drag: RefCell<Option<Rc<Carried>>>,
    hovering: Hovering,
    /// Moves are told of at the next turn, all at once.
    moved: Cell<bool>,
    watch: Cell<Option<u64>>,
    /// Chosen instead of the item.
    source: RefCell<Option<WeakObj>>,
    /// What `start()` allows, instead of `supportedActions`.
    actions: Cell<Option<u32>>,
    /// The desktop has it.
    outside: Cell<bool>,
    /// Loads `imageSource`.
    picture: RefCell<Option<Obj>>,
    #[cfg(feature = "native")]
    ended: RefCell<Option<Box<dyn FnOnce(u32)>>>,
}

fn state(d: &Obj) -> &Dragging {
    d.state().expect("only Drag drags")
}

pub(crate) fn texts(v: &Value) -> Vec<String> {
    match v {
        Value::Array(a) => a.iter().map(|v| v.text().to_string()).collect(),
        _ => Vec::new(),
    }
}

fn scene_and_spot(d: &Obj) -> Option<(Scene, Point)> {
    let o = d.parent().filter(is_item)?;
    let hot = if let Value::Point(p) = d.get(drag::HOT_SPOT) { p } else { Point::default() };
    Some((scene::of(&o)?, item::to_scene(&o).map(hot)))
}

fn picture(d: &Obj) -> Option<Obj> {
    let url = d.string(drag::IMAGE_SOURCE);
    if url.is_empty() {
        return None;
    }
    let url = d.parent().map_or_else(|| url.to_string(), |o| image::resolve(&o, &url));
    let size = d.get(drag::IMAGE_SOURCE_SIZE).as_size().unwrap_or_default();
    Some(image::load(d.engine(), &url, size))
}

fn source(d: &Obj) -> Option<Obj> {
    let chosen = state(d).source.borrow().clone();
    chosen.map_or_else(|| d.parent(), |w| w.upgrade())
}

fn weak(o: Option<Obj>) -> WeakObj {
    o.map(|o| o.downgrade()).unwrap_or_default()
}

fn start(d: &Obj) {
    let s = state(d);
    let supported = s.actions.take().unwrap_or(d.num(drag::SUPPORTED_ACTIONS) as u32) & ALL_ACTIONS;
    // The data is only for drags across the desktop: see drag_drop_nested.
    let carried = Carried {
        source: weak(source(d)),
        keys: texts(&d.get(drag::KEYS)),
        supported: Cell::new(supported),
        proposed: Cell::new(d.num(drag::PROPOSED_ACTION) as u32),
        ..Carried::default()
    };
    *s.drag.borrow_mut() = Some(Rc::new(carried));
    if let Some(o) = d.parent().filter(is_item) {
        let me = d.downgrade();
        let id = item::watch(&o, move |_, c| {
            if matches!(c, Change::Geometry(_) | Change::Parent)
                && let Some(d) = me.upgrade()
            {
                moves(&d);
            }
        });
        s.watch.set(Some(id));
    }
    settle(d);
}

fn moves(d: &Obj) {
    if state(d).moved.replace(true) {
        return;
    }
    let me = d.downgrade();
    d.engine().later(move || {
        if let Some(d) = me.upgrade().filter(|d| !d.is_destroyed() && state(d).moved.get()) {
            settle(&d);
        }
    });
}

/// Tells the areas where the item is now.
fn settle(d: &Obj) {
    let s = state(d);
    s.moved.set(false);
    let Some(carried) = s.drag.borrow().clone() else { return };
    let Some((scene, at)) = scene_and_spot(d) else { return };
    s.hovering.go(&scene, at, &carried);
    d.set(drag::TARGET, Value::object(s.hovering.target()));
}

fn end(d: &Obj) -> Option<Rc<Carried>> {
    let s = state(d);
    let carried = s.drag.take()?;
    s.moved.set(false);
    if let (Some(id), Some(o)) = (s.watch.take(), d.parent()) {
        item::unwatch(&o, id);
    }
    Some(carried)
}

fn cancel(d: &Obj) {
    let Some(carried) = end(d) else { return };
    state(d).hovering.leave(&carried);
    d.set(drag::TARGET, Value::Null);
    d.set(drag::ACTIVE, false);
}

fn drop_it(d: &Obj) -> u32 {
    let s = state(d);
    if s.moved.get() {
        settle(d);
    }
    let Some(carried) = end(d) else { return 0 };
    let action = s.hovering.let_fall(&carried);
    d.set(drag::ACTIVE, false);
    action
}

impl Native for Dragging {
    fn changed(&self, d: &Obj, slot: Slot, _: &Value) {
        match slot {
            drag::ACTIVE if self.outside.get() => {}
            drag::ACTIVE => {
                let (on, has) = (d.flag(slot), self.drag.borrow().is_some());
                if on == has {
                    return;
                }
                if !on {
                    cancel(d);
                } else if d.num(drag::DRAG_TYPE) == AUTOMATIC {
                    // The desktop's own loop runs the drag. It begins once the change is told.
                    let me = d.downgrade();
                    d.engine().later(move || {
                        if let Some(d) = me.upgrade().filter(|d| !d.is_destroyed() && d.flag(drag::ACTIVE)) {
                            let _ = start_outside(&d, None);
                        }
                    });
                } else if d.num(drag::DRAG_TYPE) != 0.0 {
                    start(d);
                }
            }
            drag::IMAGE_SOURCE | drag::IMAGE_SOURCE_SIZE => *self.picture.borrow_mut() = picture(d),
            drag::HOT_SPOT if self.drag.borrow().is_some() => moves(d),
            drag::PROPOSED_ACTION => {
                if let Some(drag) = &*self.drag.borrow() {
                    drag.proposed.set(d.num(slot) as u32);
                    self.hovering.restless.set(true);
                    moves(d);
                }
            }
            _ => {}
        }
    }

    fn filter(&self, d: &Obj, slot: Slot, value: Value) -> Option<Value> {
        if slot == drag::SOURCE {
            *self.source.borrow_mut() = Some(weak(value.as_object()));
            d.announce(slot);
            return None;
        }
        Some(value)
    }

    fn read(&self, d: &Obj, _: Slot) -> Value {
        Value::object(source(d))
    }

    fn reset(&self, d: &Obj, slot: Slot) -> bool {
        if slot != drag::SOURCE {
            return false;
        }
        self.source.take();
        d.announce(slot);
        true
    }

    fn leaving(&self, d: &Obj) {
        if let Some(carried) = end(d) {
            self.hovering.leave(&carried);
        }
    }
}

// Drags across the desktop

/// Of a scene: what is dragged over it from elsewhere, and what it gave away itself.
#[derive(Default)]
pub struct State {
    drag: RefCell<Option<Rc<Carried>>>,
    hovering: Hovering,
    given: RefCell<WeakObj>,
    /// The code that called `startDrag()`.
    waiting: RefCell<Option<Suspended>>,
}

fn mime_data(d: &Obj) -> Vec<(String, Vec<u8>)> {
    let Value::Js(r) = d.get(drag::MIME_DATA) else { return Vec::new() };
    let js = d.engine().js();
    let bytes = |v: &Value| match v {
        Value::Js(r) => js.bytes(r).unwrap_or_else(|| {
            let lines: Vec<String> = js.entries(r).iter().map(|(_, v)| v.text().to_string()).collect();
            lines.join("\r\n").into_bytes()
        }),
        Value::Array(a) => a.iter().map(|v| v.text().to_string()).collect::<Vec<_>>().join("\r\n").into_bytes(),
        v => v.text().to_string().into_bytes(),
    };
    js.entries(&r).iter().map(|(k, v)| (k.to_string(), bytes(v))).collect()
}

/// The code that calls it waits for the drag's end, as in Qt. Where it can't, it gets `Qt.IgnoreAction` at once, and
/// `dragFinished` tells the action.
fn start_outside(d: &Obj, actions: Option<u32>) -> R {
    let nothing = Ok(Value::Number(0.0));
    let s = state(d);
    let Some((scene, _)) = scene_and_spot(d).filter(|_| !s.outside.get()) else { return nothing };
    let Some(window) = scene.client().window() else { return nothing };
    let data = mime_data(d);
    if data.is_empty() {
        return nothing;
    }
    let hot_spot = if let Value::Point(p) = d.get(drag::HOT_SPOT) { p } else { Point::default() };
    let actions = actions.unwrap_or(d.num(drag::SUPPORTED_ACTIONS) as u32) & ALL_ACTIONS;
    let image = s.picture.borrow().as_ref().and_then(|p| image::pixels_at(p, scene.scale()));
    *scene.0.drag.waiting.borrow_mut() = d.engine().suspend();
    hand_over(d, &scene, &*window, DragSpec { data, image, hot_spot, actions });
    nothing
}

fn hand_over(d: &Obj, scene: &Scene, window: &dyn Window, what: DragSpec) {
    state(d).outside.set(true);
    *scene.0.drag.given.borrow_mut() = d.downgrade();
    window.start_drag(what);
    d.set(drag::ACTIVE, true);
    d.emit(drag::DRAG_STARTED, &[]);
}

/// Lets the desktop carry what native code drags out of an item. `ended` hears the `Qt.DropAction`, 0 for none.
#[cfg(feature = "native")]
pub fn give(o: &Obj, what: DragSpec, ended: impl FnOnce(u32) + 'static) {
    let d = o.attached(&DRAG);
    let is_free = !what.data.is_empty() && !state(&d).outside.get();
    let scene = scene::of(o).filter(|_| is_free);
    let Some((window, scene)) = scene.and_then(|s| Some((s.client().window()?, s))) else { return ended(0) };
    *state(&d).ended.borrow_mut() = Some(Box::new(ended));
    hand_over(&d, &scene, &*window, what);
}

/// The desktop ended a drag the window started, with this `Qt.DropAction`.
pub fn finished(s: &Scene, action: u32) {
    let given = s.0.drag.given.take().upgrade();
    let waiting = s.0.drag.waiting.take();
    let told = Value::Number(f64::from(action));
    s.lose_mouse();
    if let Some(d) = given.filter(|d| !d.is_destroyed()) {
        d.set(drag::ACTIVE, false);
        state(&d).outside.set(false);
        d.emit(drag::DRAG_FINISHED, std::slice::from_ref(&told));
        #[cfg(feature = "native")]
        if let Some(ended) = state(&d).ended.take() {
            ended(action);
        }
    }
    if let Some(code) = waiting {
        code.resume(Ok(told));
    }
}

/// The window went away first.
pub fn abandoned(s: &Scene) {
    if s.0.drag.waiting.borrow().is_some() || s.0.drag.given.borrow().upgrade().is_some() {
        finished(s, 0);
    }
}

/// What is dragged now, if it comes from this program.
fn given(s: &Scene) -> Option<Obj> {
    scene::all(s.engine()).iter().find_map(|s| s.0.drag.given.borrow().upgrade())
}

/// The action Qt proposes: by the keys held, then moving what is the program's own and copying what isn't.
fn propose(s: &Scene, supported: u32) -> u32 {
    let held = platform(s.engine()).map(|p| p.modifiers()).unwrap_or_default();
    let asked = match (held.contains(Modifiers::CONTROL), held.contains(Modifiers::SHIFT)) {
        (true, true) => LINK,
        (true, false) => COPY,
        (false, true) => MOVE,
        _ if held.contains(Modifiers::ALT) => LINK,
        _ if given(s).is_some() => MOVE,
        _ => COPY,
    };
    [asked, COPY, MOVE, LINK].into_iter().find(|a| supported & a != 0).unwrap_or(0)
}

/// The action with which the scene took what was last dragged over it.
pub(crate) fn answer(s: &Scene) -> u32 {
    s.0.drag.hovering.answer.get()
}

/// Whether something in the scene takes what is dragged over it.
pub(crate) fn from_outside(s: &Scene, e: &DropEvent) -> bool {
    let state = &s.0.drag;
    let with = |formats: Vec<String>, data: Vec<(String, Vec<u8>)>, supported: u32, proposed: u32| {
        let source = weak(given(s).as_ref().and_then(source));
        let (supported, proposed) = (Cell::new(supported), Cell::new(proposed));
        Rc::new(Carried { source, keys: formats.clone(), formats, data, supported, proposed })
    };
    match e {
        DropEvent::Enter { pos, formats, actions } => {
            let drag = with(formats.clone(), Vec::new(), *actions, propose(s, *actions));
            *state.drag.borrow_mut() = Some(drag.clone());
            state.hovering.go(s, *pos, &drag)
        }
        DropEvent::Move { pos, actions } => {
            let Some(drag) = state.drag.borrow().clone() else { return false };
            drag.supported.set(*actions);
            drag.proposed.set(propose(s, *actions));
            state.hovering.go(s, *pos, &drag)
        }
        DropEvent::Leave => {
            if let Some(drag) = state.drag.take() {
                state.hovering.leave(&drag);
            }
            false
        }
        DropEvent::Drop { pos, data, action } => {
            let Some(was) = state.drag.take() else { return false };
            let formats = data.iter().map(|(f, _)| f.clone()).collect();
            let supported = was.supported.get();
            let proposed = if given(s).is_some() { propose(s, supported) } else { *action };
            let drag = with(formats, data.clone(), supported, proposed);
            state.hovering.at.set(*pos);
            state.hovering.let_fall(&drag) != 0
        }
    }
}

pub(crate) fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("Drag", &DRAG), ("DropArea", &DROP_AREA), ("DragEvent", &DRAG_EVENT)]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use dux_scene::InputEvent;

    #[test]
    fn drops_from_elsewhere() {
        let w = crate::fixture::create(
            r#"import QtQuick
            Window {
                property string log
                DropArea {
                    width: 100; height: 100; keys: ["text/uri-list"]
                    onEntered: d => log += `entered ${d.x} ${d.hasUrls} ${d.urls.length} ${d.proposedAction};`
                    onPositionChanged: d => log += `at ${d.y};`
                    onExited: log += "exited;"
                    onDropped: d => {
                        log += `dropped ${d.urls[1]} ${d.source} ${d.hasText} ${JSON.stringify(d.text)};`
                        d.acceptProposedAction()
                    }
                }
            }"#,
        );
        let s = crate::window::scene_of(&w).unwrap();
        s.set_size(dux_scene::Size::new(200.0, 200.0));
        let send = |e| s.input(&InputEvent::Drop(e));
        let enter = |x, format: &str| {
            send(DropEvent::Enter { pos: Point::new(x, 10.0), formats: vec![format.into()], actions: 5 })
        };
        assert!(!enter(10.0, "text/plain"));
        assert!(enter(10.0, "text/uri-list"));
        assert!(send(DropEvent::Move { pos: Point::new(10.0, 20.0), actions: 5 }));
        assert!(!send(DropEvent::Move { pos: Point::new(150.0, 20.0), actions: 5 }));
        assert!(!send(DropEvent::Leave));
        assert!(enter(20.0, "text/uri-list"));
        let data = vec![("text/uri-list".to_string(), b"file:///a\r\nfile:///b%20c\r\n".to_vec())];
        assert!(send(DropEvent::Drop { pos: Point::new(20.0, 10.0), data, action: 1 }));
        let log = w.ty().slot(dux_engine::Atom::new("log")).unwrap();
        assert_eq!(
            w.string(log).as_ref(),
            r#"entered 10 true 0 1;at 20;exited;entered 20 true 0 1;dropped file:///b c null true "file:///a\nfile:///b c\n";"#
        );
    }

    /// A folder opened under a drag that rests. Only what the drag has entered can take it.
    #[test]
    fn nothing_new_takes_a_drop() {
        let w = crate::fixture::create(
            r#"import QtQuick
            Window {
                property string log
                property bool open
                DropArea {
                    width: 100; height: 100; enabled: !open; visible: !open
                    onEntered: log += "folder;"
                    onDropped: d => { log += "in folder;"; d.accept() }
                }
                DropArea {
                    width: 100; height: 100; visible: open
                    onEntered: log += "inner;"
                    onDropped: d => { log += "in inner;"; d.accept() }
                }
            }"#,
        );
        let s = crate::window::scene_of(&w).unwrap();
        s.set_size(dux_scene::Size::new(200.0, 200.0));
        let pos = Point::new(10.0, 10.0);
        s.input(&InputEvent::Drop(DropEvent::Enter { pos, formats: vec!["text/plain".into()], actions: 5 }));
        let slot = |name| w.ty().slot(dux_engine::Atom::new(name)).unwrap();
        w.set(slot("open"), true);
        s.input(&InputEvent::Drop(DropEvent::Drop { pos, data: Vec::new(), action: 1 }));
        assert!(!w.string(slot("log")).contains("inner"));
    }
}
