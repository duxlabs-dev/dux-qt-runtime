//! A tree of items as one surface shows it: who has the focus and the pointer, what is hovered, and its frames.
//!
//! It knows nothing of the surface. `Window` and the shell's own windows give it input and take its frames through
//! [`Client`], and tests do the same without either.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use dux_engine::{Class, Ending, Engine, Obj, Value, WeakObj, class};
use dux_scene::{AccessTree, CursorShape, Frame, ImeState, InputEvent, KeyEvent, Point, Size, TouchPhase, Window};

use crate::item::{self, Change, ITEM, item as i};
use crate::{access, clock, focus, keys, pointer, reach};

class! {
    /// The item everything in a surface is under.
    pub ROOT_ITEM "QQuickRootItem": ITEM, mod root_item {
        kind: Kind::Abstract("");
    }
}

/// What a scene asks of the surface that shows it.
pub trait Client {
    /// Something changed: the surface should ask for [`Scene::frame`] at its next refresh.
    fn request_frame(&self) {
        if let Some(w) = self.window() {
            w.request_frame();
        }
    }

    fn set_cursor(&self, shape: CursorShape) {
        if let Some(w) = self.window() {
            w.set_cursor(shape);
        }
    }

    fn set_ime(&self, state: Option<ImeState>) {
        if let Some(w) = self.window() {
            w.set_ime(state);
        }
    }

    fn set_accessibility(&self, tree: Rc<AccessTree>) {
        if let Some(w) = self.window() {
            w.set_accessibility(tree);
        }
    }

    /// Can forceActiveFocus reach the window, or is the content still detached?
    fn content_attached(&self) -> bool {
        true
    }
    /// Code asks the window to close, as its close button does.
    fn close_requested(&self) {}
    /// The platform's window, once there is one.
    fn window(&self) -> Option<Rc<dyn Window>> {
        None
    }
}

/// A client for scenes nobody sees.
pub struct Unseen;

impl Client for Unseen {}

/// What changed for those who follow a scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneChange {
    Size,
    Active,
    Visibility,
    /// The window is up: those that wait for it can go in front of it.
    Shown,
    FocusItem,
    Screen,
    Scale,
}

type Watch = Rc<dyn Fn(&Scene, SceneChange)>;

#[derive(Clone)]
pub struct Scene(pub(crate) Rc<Inner>);

#[derive(Clone, Default)]
pub struct WeakScene(Weak<Inner>);

pub(crate) struct Inner {
    pub engine: Engine,
    pub content: Obj,
    /// The window object the scene belongs to.
    owner: RefCell<WeakObj>,
    /// The object `Window.window` gives, if that is another one.
    pub(crate) backing: RefCell<WeakObj>,
    client: RefCell<Rc<dyn Client>>,
    size: Cell<Size>,
    color: Cell<dux_scene::Color>,
    /// Whether the surface has the keyboard.
    keyboard: Cell<bool>,
    /// The scene of the window this one belongs to.
    above: RefCell<WeakScene>,
    /// Whether a window of the family has the keyboard.
    active: Cell<bool>,
    /// What those who follow the scene heard last.
    told_active: Cell<bool>,
    /// The keyboard left, and the items haven't heard of it.
    leaving: Cell<bool>,
    keyboard_grabs: Cell<usize>,
    borrows_keyboard: Cell<bool>,
    /// `Window.Visibility` by number.
    visibility: Cell<u32>,
    wheel: Cell<bool>,
    origin: Cell<Point>,
    scale: Cell<f64>,
    screen: Cell<Option<u64>>,
    dirty: Cell<bool>,
    pub(crate) incomplete: Cell<bool>,
    retiring: RefCell<Vec<WeakObj>>,
    after_frames: RefCell<Vec<(WeakObj, fn(&Obj))>>,
    fallback: Cell<Option<u64>>,
    watchers: RefCell<Vec<(u64, Watch)>>,
    pub focus: focus::Focus,
    pub pointer: pointer::State,
    pub(crate) drag: crate::drag::State,
    pub(crate) grabs: RefCell<Vec<crate::grab::Pending>>,
    ime: RefCell<Option<ImeState>>,
    pub(crate) access: access::State,
}

impl Drop for Inner {
    fn drop(&mut self) {
        // The view can move to a different scene before this one gets a
        // frame. Its stopped rows still belong to it. The timer only holds
        // a weak scene and can no longer transfer them to the idle queue.
        if let Some(id) = self.fallback.take() {
            self.engine.cancel(id);
            for row in self.retiring.get_mut().drain(..).filter_map(|w| w.upgrade()) {
                row.destroy_later();
            }
        }
    }
}

impl PartialEq for Scene {
    fn eq(&self, o: &Self) -> bool {
        Rc::ptr_eq(&self.0, &o.0)
    }
}

impl WeakScene {
    pub(crate) fn same(&self, o: &Self) -> bool {
        self.0.ptr_eq(&o.0)
    }

    pub fn upgrade(&self) -> Option<Scene> {
        self.0.upgrade().map(Scene)
    }

    pub(crate) fn unwatch(&self, id: u64) {
        if let Some(s) = self.upgrade() {
            s.unwatch(id);
        }
    }
}

/// The scenes of an engine, for shortcuts and for frames.
#[derive(Default)]
struct Scenes {
    all: RefCell<Vec<WeakScene>>,
    settling: Cell<bool>,
}

/// Optional engine service for overlays that intercept events before hit testing.
pub struct InputFilter(pub fn(&Scene, &InputEvent) -> bool);

/// Optional engine service that decides which shortcuts are heard.
pub struct ShortcutRules {
    /// Whether they are while another window of the family has the keyboard.
    pub in_families: fn(&Engine) -> bool,
    /// Whether a window silences the ones in an item.
    pub silences: fn(&Scene, &Obj) -> bool,
}

/// What a type does with input. Stateless, as [`item::Visual`]: the state is the object's.
///
/// `true` accepts an event: whatever is below doesn't get it, and a press brings the pointer's grab along.
#[allow(unused_variables)]
pub trait Input {
    fn press(&self, item: &Obj, e: &pointer::Pointer) -> bool {
        false
    }
    /// Follows the second [`Self::press`].
    fn double_press(&self, item: &Obj, e: &pointer::Pointer) -> bool {
        false
    }
    fn moved(&self, item: &Obj, e: &pointer::Pointer) {}
    fn released(&self, item: &Obj, e: &pointer::Pointer) {}
    /// The grab went to someone else, or the item was hidden.
    fn canceled(&self, item: &Obj) {}
    fn canceled_point(&self, item: &Obj, id: u64) {
        self.canceled(item);
    }
    fn hover_at(&self, item: &Obj, local: Point) -> bool {
        true
    }
    /// Whether what is below doesn't hear of the mouse. One that says no has still been entered.
    fn heeds_hover(&self, item: &Obj, local: Point) -> bool {
        true
    }
    /// Points of a touch screen, for items that [`set_touch`]. Others get the first one as a mouse.
    fn touch(&self, item: &Obj, e: &pointer::Pointer) -> bool {
        false
    }
    fn hover(&self, item: &Obj, e: &pointer::Pointer, how: pointer::Hover) {}
    fn wheel(&self, item: &Obj, e: &pointer::Wheel) -> bool {
        false
    }
    /// A trackpad's.
    fn pinch(&self, item: &Obj, e: &pointer::Pinch) -> bool {
        false
    }
    /// Sees the events of the items in it first, for those that [`set_filters`]. `true` keeps one from them.
    fn filter(&self, item: &Obj, child: &Obj, e: &pointer::Pointer) -> bool {
        false
    }
    /// A handler of the item has the point, which moves.
    fn passed_by(&self, item: &Obj, e: &crate::pointer::Pointer) {}
    /// An item in it lost the grab.
    fn child_canceled(&self, item: &Obj, child: &Obj) {}
    fn key(&self, item: &Obj, e: &KeyEvent) -> bool {
        false
    }
    /// `true` keeps a key from the shortcuts, so that it arrives in [`Self::key`]: text fields want Ctrl+A.
    fn overrides_shortcut(&self, item: &Obj, e: &KeyEvent) -> bool {
        false
    }
    /// Why the focus comes or goes. First of all, so that whoever hears of the change already sees it.
    fn focus_reason(&self, item: &Obj, reason: u32) {}
    /// The focus is about to come or go. Nobody has heard of it.
    fn focusing(&self, item: &Obj, on: bool, reason: u32) {}
    fn tab_order(&self, item: &Obj) -> Option<Vec<crate::focus::TabEntry>> {
        None
    }
    fn focus_tab(&self, item: &Obj, id: usize, reason: u32) -> bool {
        false
    }
    fn focused(&self, item: &Obj, on: bool, reason: u32) {}
    /// Tab went to `inner`, which is in the item.
    fn tabbed_into(&self, item: &Obj, inner: &Obj) {}
    /// Whether text can be typed into it.
    fn editable(&self, item: &Obj) -> bool {
        false
    }
    /// Whether Tab stops at it where it only stops at fields and lists, as on macOS.
    fn takes_tab(&self, item: &Obj) -> bool {
        self.editable(item)
    }
    /// The caret and the text around it, for an item that takes text.
    fn ime_state(&self, item: &Obj) -> Option<ImeState> {
        None
    }
    fn ime(&self, item: &Obj, e: &dux_scene::ImeEvent) -> bool {
        false
    }
    /// `Qt.inputMethod.reset()` and `commit()`: what is being composed goes, or stays as text.
    fn ime_end(&self, item: &Obj, commit: bool) {}
    fn drag(&self, item: &Obj, e: &crate::drag::DragMove) -> bool {
        false
    }
}

/// What scenes keep with each item.
#[derive(Default)]
pub struct Station {
    pub(crate) input: Cell<Option<&'static dyn Input>>,
    pub(crate) focus: focus::Place,
    pub(crate) handlers: RefCell<Vec<(WeakObj, &'static dyn pointer::Handling)>>,
    pub(crate) cursor: Cell<Option<CursorShape>>,
    pub(crate) buttons: Cell<u32>,
    pub(crate) hovers: Cell<bool>,
    pub(crate) touch: Cell<bool>,
    pub(crate) filters: Cell<bool>,
    pub(crate) keeps_grab: Cell<bool>,
    pub(crate) drops: Cell<bool>,
    pub(crate) shields: Cell<bool>,
    pub(crate) shut: Cell<bool>,
}

impl Station {
    /// Whether anything asks the item about the pointer.
    pub(crate) fn answers(&self) -> bool {
        self.input.get().is_some()
            || self.buttons.get() != 0
            || self.hovers.get()
            || self.touch.get()
            || self.shields.get()
            || self.shut.get()
            || self.cursor.get().is_some()
            || !self.handlers.borrow().is_empty()
    }
}

/// Changes what an item wants of the pointer.
fn want<T: Copy + PartialEq>(o: &Obj, cell: &Cell<T>, to: T) {
    if cell.replace(to) != to {
        reach::forget(o);
    }
}

pub(crate) fn station(o: &Obj) -> &Station {
    item::state(o).station()
}

/// Gives a type its input. For `Native::begin`.
pub fn set_input(o: &Obj, input: &'static dyn Input) {
    station(o).input.set(Some(input));
    reach::forget(o);
}

pub(crate) fn input(o: &Obj) -> Option<&'static dyn Input> {
    if o.is_destroyed() { None } else { item::state(o).station.get()?.input.get() }
}

/// The mouse buttons an item wants presses of.
pub fn set_buttons(o: &Obj, buttons: u32) {
    want(o, &station(o).buttons, buttons);
}

pub fn set_hovers(o: &Obj, on: bool) {
    want(o, &station(o).hovers, on);
}

pub fn set_touch(o: &Obj, on: bool) {
    want(o, &station(o).touch, on);
}

pub fn set_filters(o: &Obj, on: bool) {
    station(o).filters.set(on);
}

/// Whether the item's grab may be taken by a [`Input::filter`] or a handler.
pub(crate) fn filters(o: &Obj) -> bool {
    station(o).filters.get()
}

pub fn set_keeps_grab(o: &Obj, on: bool) {
    station(o).keeps_grab.set(on);
}

pub fn keeps_grab(o: &Obj) -> bool {
    item::is_item(o) && item::state(o).station.get().is_some_and(|s| s.keeps_grab.get())
}

/// Nothing behind the item is hovered or dropped on while it shows, wherever the pointer is, as with a modal popup.
pub fn set_shields(o: &Obj, on: bool) {
    want(o, &station(o).shields, on);
}

/// Keeps presses, wheels and hovering from what is in the item. What has a point or is hovered already goes on.
pub fn set_shut(o: &Obj, on: bool) {
    want(o, &station(o).shut, on);
    if let Some(s) = of(o) {
        s.look_again();
    }
}

pub fn set_drops(o: &Obj, on: bool) {
    station(o).drops.set(on);
}

/// `None` for the cursor of what is behind the item.
pub fn set_cursor(o: &Obj, shape: Option<CursorShape>) {
    want(o, &station(o).cursor, shape);
    if let Some(s) = of(o) {
        s.look_again();
    }
}

/// The scene an item is in.
pub fn of(o: &Obj) -> Option<Scene> {
    if o.is_destroyed() { None } else { item::state(o).scene.borrow().upgrade() }
}

/// All scenes of an engine, the oldest first.
pub fn all(e: &Engine) -> Vec<Scene> {
    e.provided_or(Scenes::default).all.borrow().iter().filter_map(WeakScene::upgrade).collect()
}

/// Whether an item is in a window that was never opened or was put away. One in no window at all is not: a
/// ShaderEffectSource may show it. A binding that asks runs again when the item or one around it moves.
pub fn is_unopened(o: &Obj) -> bool {
    let top = || std::iter::successors(Some(o.clone()), |o| o.read(i::PARENT).as_object()).last();
    item::is_item(o) && of(o).is_none() && top().is_some_and(|top| all(o.engine()).iter().any(|s| *s.content() == top))
}

/// The scene a window object shows.
pub fn owned_by(o: &Obj) -> Option<Scene> {
    all(o.engine()).into_iter().find(|s| s.owner().as_ref() == Some(o))
}

pub fn shown_in(o: &Obj) -> Option<Scene> {
    if item::is_item(o) { of(o) } else { owned_by(o) }
}

pub fn around(o: &Obj) -> Option<Scene> {
    std::iter::successors(o.parent(), Obj::parent).find_map(|p| shown_in(&p))
}

#[derive(Default)]
struct Presses(Cell<u64>);

/// How often a key, a button or a finger was pressed in any window of the engine.
pub fn presses(e: &Engine) -> u64 {
    e.provided::<Presses>().map_or(0, |count| count.0.get())
}

/// The scene that has the keyboard.
pub fn with_keyboard(e: &Engine) -> Option<Scene> {
    all(e).into_iter().find(|s| s.0.keyboard.get())
}

/// Finds which windows are active: with the keyboard in one, all of its family.
fn find_active(e: &Engine) -> Vec<Scene> {
    let all = all(e);
    let lively: Vec<_> = all.iter().filter(|s| s.0.keyboard.get()).map(Scene::head).collect();
    for s in &all {
        s.0.active.set(s.0.keyboard.get() || s.is_visible() && lively.contains(&s.head()));
    }
    all
}

/// Takes the focus from the windows the keyboard left. Items that lose it can see whether their window is still active.
fn let_leave(all: &[Scene]) {
    for s in all {
        if s.0.leaving.take() {
            s.set_focused(false);
        }
    }
}

/// Tells the windows that are active now or no longer, these first.
fn tell_active(e: &Engine) {
    let_leave(&find_active(e));
    let (gain, lose): (Vec<_>, Vec<_>) =
        find_active(e).into_iter().filter(|s| s.0.told_active.get() != s.is_active()).partition(Scene::is_active);
    for s in lose.into_iter().chain(gain) {
        let on = s.is_active();
        if s.0.told_active.replace(on) != on {
            if s.grabbed() {
                s.focus_content(on);
            }
            s.tell(SceneChange::Active);
        }
    }
}

/// Has each visible scene ask for a frame. False when there are no scenes at all.
pub(crate) fn ask_for_frames(e: &Engine) -> bool {
    let all = all(e);
    all.iter().filter(|s| s.is_visible()).for_each(|s| s.client().request_frame());
    !all.is_empty()
}

/// Only a view's own delegates use this path. Shared model instances
/// may still have another user. End QML lifetime before unlinking visually.
pub(crate) fn retire_row(o: &Obj) {
    retire_row_after(o, |_| {});
}

/// The same after `before`, which gets what the row owns.
pub(crate) fn retire_row_after(o: &Obj, before: impl FnOnce(&[Obj])) {
    if !item::is_item(o) {
        return o.retire_as(Ending::Row);
    }
    let Some(scene) = of(o).filter(Scene::is_visible) else {
        return o.retire_with(Ending::Row, before, Obj::destroy_later);
    };
    o.retire_with(Ending::Row, before, |row| {
        item::show_in(row, None);
        scene.0.retiring.borrow_mut().push(row.downgrade());
        scene.mark();
        // A minimized or occluded window may never receive a frame.
        if scene.0.fallback.get().is_none() {
            let weak = scene.downgrade();
            let id = row.engine().after(Duration::from_millis(100), move || {
                if let Some(scene) = weak.upgrade() {
                    scene.0.fallback.set(None);
                    scene.after_frame();
                }
            });
            scene.0.fallback.set(Some(id));
        }
    });
}

#[derive(Default)]
struct Disposal(RefCell<std::collections::VecDeque<WeakObj>>);

impl Disposal {
    fn drain(engine: &Engine) {
        let queue = engine.provided_or(Self::default);
        // Reclaim a normal viewport in one batch. Yield between batches of
        // a large reset. Yielding on *each* queued handler allows the next
        // viewport to arrive before even one row's buffers can be reused.
        let until = Instant::now() + Duration::from_millis(4);
        loop {
            let row = queue.0.borrow_mut().pop_front();
            let Some(row) = row else { return };
            if let Some(row) = row.upgrade() {
                row.destroy();
            }
            if Instant::now() >= until {
                if !queue.0.borrow().is_empty() {
                    engine.after_with_engine(Duration::ZERO, Self::drain);
                }
                return;
            }
        }
    }
}

impl Scene {
    fn after_frame(&self) {
        if let Some(id) = self.0.fallback.take() {
            self.0.engine.cancel(id);
        }
        let mut rows = self.0.retiring.borrow_mut();
        if rows.is_empty() {
            return;
        }
        let queue = self.0.engine.provided_or(Disposal::default);
        let start = queue.0.borrow().is_empty();
        queue.0.borrow_mut().extend(rows.drain(..));
        if start {
            self.0.engine.after_with_engine(Duration::ZERO, Disposal::drain);
        }
    }

    pub fn new(engine: &Engine) -> Self {
        Self::under(engine, &ROOT_ITEM)
    }

    /// `root` is the class of the item everything is under, a [`ROOT_ITEM`].
    fn under(engine: &Engine, root: &'static Class) -> Self {
        let content = Obj::of(engine, root);
        focus::set_scope(&content);
        let s = Self(Rc::new(Inner {
            engine: engine.clone(),
            content: content.clone(),
            owner: RefCell::default(),
            backing: RefCell::default(),
            client: RefCell::new(Rc::new(Unseen)),
            size: Cell::default(),
            color: Cell::new(dux_scene::Color::WHITE),
            keyboard: Cell::default(),
            above: RefCell::default(),
            active: Cell::default(),
            told_active: Cell::default(),
            leaving: Cell::default(),
            keyboard_grabs: Cell::default(),
            borrows_keyboard: Cell::default(),
            visibility: Cell::default(),
            wheel: Cell::default(),
            origin: Cell::default(),
            scale: Cell::new(crate::host::platform(engine).map_or(1.0, |p| p.window_scale(None))),
            screen: Cell::default(),
            dirty: Cell::new(true),
            incomplete: Cell::default(),
            retiring: RefCell::default(),
            after_frames: RefCell::default(),
            fallback: Cell::default(),
            watchers: RefCell::default(),
            focus: focus::Focus::default(),
            pointer: pointer::State::default(),
            drag: crate::drag::State::default(),
            grabs: RefCell::default(),
            ime: RefCell::default(),
            access: access::State::default(),
        }));
        let scenes = engine.provided_or(Scenes::default);
        scenes.all.borrow_mut().retain(|s| s.0.strong_count() > 0);
        scenes.all.borrow_mut().push(s.downgrade());
        *item::state(&content).scene.borrow_mut() = s.downgrade();
        let weak = s.downgrade();
        item::set_root(&content, move || {
            if let Some(s) = weak.upgrade() {
                s.mark();
            }
        });
        s
    }

    /// One whose items have no window until [`Self::attach`].
    pub fn detached(engine: &Engine, root: &'static Class) -> Self {
        let s = Self::under(engine, root);
        *item::state(s.content()).scene.borrow_mut() = WeakScene::default();
        s
    }

    /// The window its items are in was made.
    pub fn attach(&self) {
        if of(self.content()).is_some() {
            return;
        }
        enter(self.content(), Some(self));
        item::settle_visible(self.content());
        focus::refresh(self.content());
    }

    /// The window was put away: the items stay, but none of them is visible.
    pub fn detach(&self) {
        if of(self.content()).is_none() {
            return;
        }
        if self.0.borrows_keyboard.get() {
            self.set_focused(false);
        }
        self.let_go(self.content(), true);
        enter(self.content(), None);
        item::settle_visible(self.content());
    }

    pub fn downgrade(&self) -> WeakScene {
        WeakScene(Rc::downgrade(&self.0))
    }

    pub fn engine(&self) -> &Engine {
        &self.0.engine
    }

    pub fn content(&self) -> &Obj {
        &self.0.content
    }

    pub fn set_client(&self, c: Rc<dyn Client>) {
        *self.0.client.borrow_mut() = c;
    }

    pub fn client(&self) -> Rc<dyn Client> {
        self.0.client.borrow().clone()
    }

    pub fn owner(&self) -> Option<Obj> {
        self.0.owner.borrow().upgrade()
    }

    /// The object `Window.window` gives.
    pub fn window_object(&self) -> Option<Obj> {
        let owner = self.owner()?;
        Some(if owner.is_class(&crate::window::WINDOW) { owner } else { crate::backing::of(self, &owner) })
    }

    pub fn set_owner(&self, o: &Obj) {
        *self.0.owner.borrow_mut() = o.downgrade();
    }

    /// Calls `f` for changes until [`Self::unwatch`].
    pub fn watch(&self, f: impl Fn(&Self, SceneChange) + 'static) -> u64 {
        let id = self.0.engine.next_id();
        self.0.watchers.borrow_mut().push((id, Rc::new(f)));
        id
    }

    pub fn unwatch(&self, id: u64) {
        let gone = {
            let mut w = self.0.watchers.borrow_mut();
            w.iter().position(|(i, _)| *i == id).map(|i| w.remove(i))
        };
        drop(gone);
    }

    pub(crate) fn tell(&self, c: SceneChange) {
        let list: Vec<_> = self.0.watchers.borrow().iter().cloned().collect();
        for (id, f) in list {
            if self.0.watchers.borrow().iter().any(|(i, _)| *i == id) {
                f(self, c);
            }
        }
    }

    // What the surface tells

    pub fn size(&self) -> Size {
        self.0.size.get()
    }

    pub fn set_size(&self, size: Size) {
        if self.0.size.replace(size) == size {
            return;
        }
        self.mark();
        item::set_size(&self.0.content, size.w, size.h);
        self.tell(SceneChange::Size);
    }

    pub fn is_active(&self) -> bool {
        self.0.active.get()
    }

    pub fn has_keyboard(&self) -> bool {
        self.0.keyboard.get()
    }

    /// The first window of the family.
    fn head(&self) -> Self {
        let above = |s: &Self| s.0.above.borrow().upgrade();
        // The windows of a careless program can belong to each other.
        std::iter::successors(Some(self.clone()), above).take(64).last().unwrap()
    }

    /// The window belongs to that of another scene, and is active along with it.
    pub fn set_above(&self, above: Option<&Self>) {
        *self.0.above.borrow_mut() = above.map(Self::downgrade).unwrap_or_default();
        tell_active(&self.0.engine);
    }

    /// The surface got the keyboard or lost it.
    pub fn set_active(&self, on: bool) {
        self.0.keyboard.set(on);
        self.0.leaving.set(!on);
        let e = &self.0.engine;
        if on {
            let_leave(&find_active(e));
            self.set_focused(true);
            return tell_active(e);
        }
        keys::let_go(self);
        // On its way to another window, the keyboard leaves this one first.
        let scenes = e.provided_or(Scenes::default);
        if !scenes.settling.replace(true) {
            let weak = e.downgrade();
            e.later(move || {
                scenes.settling.set(false);
                if let Some(e) = weak.upgrade() {
                    tell_active(&e);
                }
            });
        }
    }

    /// Wayland may report keyboard activation for both ends of a grab.
    pub fn set_popup_parent(&self, parent: Option<&Self>, grab: bool) {
        self.0.borrows_keyboard.set(grab);
        self.set_above(parent);
    }

    /// A popup grab redirects Keys, but Qt still matches WindowShortcut
    /// against the window lending the keyboard. A transient window with
    /// its own keyboard activation starts a new shortcut context.
    pub(crate) fn shortcut_window(&self) -> Self {
        std::iter::successors(Some(self.clone()), |s| {
            if !s.0.borrows_keyboard.get() {
                return None;
            }
            s.0.above.borrow().upgrade()
        })
        .take(64)
        .last()
        .unwrap()
    }

    /// A grabbing popup borrows the keyboard and the mouse. What has the focus here keeps it, though it gets no keys.
    pub fn lend_to_popup(&self) {
        let n = self.0.keyboard_grabs.get();
        self.0.keyboard_grabs.set(n + 1);
        self.set_focused(self.0.keyboard.get());
        if n == 0 {
            self.fall_asleep();
        }
    }

    /// `look`: whether what lies under a mouse that rests is hovered at once.
    pub fn take_from_popup(&self, look: bool) {
        let n = self.0.keyboard_grabs.get();
        self.0.keyboard_grabs.set(n.saturating_sub(1));
        self.set_focused(self.0.keyboard.get());
        if n == 1 {
            self.wake(look);
        }
    }

    pub(crate) fn grabbed(&self) -> bool {
        self.0.keyboard_grabs.get() != 0
    }

    /// The keyboard's part of [`Self::set_active`]. For popups, which take keys while their parent stays active.
    pub fn set_focused(&self, on: bool) {
        // While a popup has it, the focus goes only when the whole family isn't active any more.
        if !self.grabbed() {
            self.focus_content(on);
        }
        if !on || self.grabbed() {
            keys::let_go(self);
        }
    }

    fn focus_content(&self, on: bool) {
        focus::set(&self.0.content, on, focus::ACTIVE_WINDOW);
    }

    /// The surface was hidden. Its items keep the focus among themselves until the desktop gives it to another.
    pub fn set_inactive(&self) {
        self.0.keyboard.set(false);
        self.0.active.set(false);
    }

    pub fn visibility(&self) -> u32 {
        self.0.visibility.get()
    }

    pub(crate) fn in_wheel(&self) -> bool {
        self.0.wheel.get()
    }

    pub fn is_visible(&self) -> bool {
        self.visibility() != 0
    }

    pub fn set_visibility(&self, v: u32) {
        let before = self.0.visibility.replace(v);
        if before == v {
            return;
        }
        if v != 0 {
            self.mark();
            if before == 0 {
                self.0.pointer.came_back.set(true);
            }
        } else {
            self.forget_pointer();
        }
        self.tell(SceneChange::Visibility);
        if v != 0 {
            tell_active(&self.0.engine);
        }
    }

    pub fn shown(&self) {
        self.tell(SceneChange::Shown);
    }

    /// Where the surface is on the desktop, for global coordinates.
    pub fn origin(&self) -> Point {
        self.0.origin.get()
    }

    pub fn set_origin(&self, p: Point) {
        self.0.origin.set(p);
    }

    pub fn scale(&self) -> f64 {
        self.0.scale.get()
    }

    pub fn set_scale(&self, scale: f64) {
        if self.0.scale.replace(scale) != scale {
            rescaled(&self.0.content);
            self.mark();
            self.tell(SceneChange::Scale);
        }
    }

    pub fn screen(&self) -> Option<u64> {
        self.0.screen.get()
    }

    pub fn set_screen(&self, id: Option<u64>) {
        if self.0.screen.replace(id) != id {
            self.tell(SceneChange::Screen);
        }
    }

    pub fn set_color(&self, c: dux_scene::Color) {
        if self.0.color.replace(c) != c {
            self.mark();
        }
    }

    // Frames

    /// Something needs drawing.
    pub fn mark(&self) {
        self.0.access.stale.set(true);
        if !self.0.dirty.replace(true) {
            self.client().request_frame();
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.0.dirty.get()
    }

    /// Moves animations to `now` and draws. `None` when the last frame still holds.
    pub fn frame(&self, now: Instant) -> Option<Frame> {
        self.advance(now);
        crate::backing::frame(self, || self.take())
    }

    /// The first half of [`Self::frame`]: everything is where it belongs at `now`.
    pub fn advance(&self, now: Instant) {
        clock::tick(&self.0.engine, now);
        // The mouse finds items where the layout puts them, and what they do about it is laid out as well.
        crate::polish::flush(&self.0.engine);
        self.look();
        crate::polish::flush(&self.0.engine);
        crate::grab::run(self);
        if clock::leads(&self.0.engine, Rc::as_ptr(&self.0) as usize, now, self.is_dirty()) {
            self.client().request_frame();
        }
        self.update_ime();
        access::update(self);
    }

    /// Calls `f` after each frame the item's scene draws, as long as the item is in this one.
    pub fn after_frames(&self, item: &Obj, f: fn(&Obj)) {
        let mut all = self.0.after_frames.borrow_mut();
        all.retain(|(o, _)| !o.is(item) && o.upgrade().is_some());
        all.push((item.downgrade(), f));
    }

    /// The end of [`Self::after_frames`].
    pub fn forget_frames(&self, item: &Obj) {
        self.0.after_frames.borrow_mut().retain(|(o, _)| !o.is(item));
    }

    fn tell_after_frame(&self) {
        let here = self.downgrade();
        self.engine().later(move || {
            let Some(s) = here.upgrade() else { return };
            s.0.after_frames.borrow_mut().retain(|(o, _)| o.upgrade().is_some_and(|o| of(&o).as_ref() == Some(&s)));
            let all = s.0.after_frames.borrow().clone();
            for (o, f) in all {
                if let Some(o) = o.upgrade().filter(|o| !o.is_ending()) {
                    f(&o);
                }
            }
        });
    }

    /// The second half.
    pub fn take(&self) -> Option<Frame> {
        let frame = self.0.dirty.replace(false).then(|| self.record()).flatten();
        if self.0.fallback.get().is_some() {
            self.after_frame();
        }
        if frame.is_some() && !self.0.after_frames.borrow().is_empty() {
            self.tell_after_frame();
        }
        frame
    }

    fn record(&self) -> Option<Frame> {
        // Even a hidden root consumes its pending frame.
        item::new_revision();
        self.0.incomplete.set(false);
        let mut frame = self.draw();
        if self.0.incomplete.get() {
            return None;
        }
        frame.clear_backdrop(self.scale());
        Some(frame)
    }

    /// The frame as it is now, whatever was drawn before.
    pub fn draw(&self) -> Frame {
        let mut list = dux_scene::DisplayList::default();
        // Hidden items are left out by their parents: the content item has none.
        if self.0.content.flag(i::VISIBLE) {
            item::root(&self.0.content, &mut list);
        }
        Frame { list: Rc::new(list), size: self.size(), clear: self.0.color.get() }
    }

    // Input

    /// Whether anything used the event.
    pub fn input(&self, e: &InputEvent) -> bool {
        let presses = match e {
            InputEvent::PointerPress { .. } | InputEvent::Touch { phase: TouchPhase::Begin, .. } => true,
            InputEvent::Key(k) => k.pressed && !k.repeat,
            _ => false,
        };
        if presses {
            let count = self.engine().provided_or(Presses::default);
            count.0.set(count.0.get() + 1);
        }
        if let Some(filter) = self.engine().provided::<InputFilter>()
            && (filter.0)(self, e)
        {
            return true;
        }
        // Handlers may drop whoever holds the scene.
        let me = self.clone();
        match e {
            InputEvent::Key(k) => keys::deliver(&me, k),
            InputEvent::Ime(e) => {
                let Some(o) = me.focus_item() else { return false };
                let used = input(&o).is_some_and(|i| i.ime(&o, e));
                me.update_ime();
                used
            }
            InputEvent::Drop(d) => crate::drag::from_outside(&me, d),
            InputEvent::Wheel { .. } => {
                // A QML WheelHandler can assign contentY itself, bypassing
                // Flickable's native wheel handler entirely.
                let outer = me.0.wheel.replace(true);
                let used = pointer::deliver(&me, e);
                me.0.wheel.set(outer);
                used
            }
            e => pointer::deliver(&me, e),
        }
    }

    /// The action for what the last [`InputEvent::Drop`] brought, as [`dux_scene::WindowHandler::drop_action`] tells it.
    pub fn drop_action(&self) -> u32 {
        crate::drag::answer(self)
    }

    pub fn focus_item(&self) -> Option<Obj> {
        self.0.focus.item()
    }

    /// Tells the platform where text goes, when that changed.
    pub fn update_ime(&self) {
        let now = self.focus_item().and_then(|o| input(&o)?.ime_state(&o));
        if *self.0.ime.borrow() != now {
            (*self.0.ime.borrow_mut()).clone_from(&now);
            self.client().set_ime(now);
        }
    }

    pub fn ime(&self) -> Option<ImeState> {
        self.0.ime.borrow().clone()
    }
}

// What items tell

/// An item got another parent. Whether it is in another scene than before.
pub(crate) fn reparented(o: &Obj, old: Option<&Obj>) -> bool {
    let left = focus::take(o, old);
    let to = item::parent_item(o).and_then(|p| of(&p));
    let from = of(o);
    if from != to {
        if let Some(s) = &from {
            s.let_go(o, true);
        }
        enter(o, to.as_ref());
    }
    focus::give(o, left);
    from != to
}

fn enter(o: &Obj, s: Option<&Scene>) {
    *item::state(o).scene.borrow_mut() = s.map(Scene::downgrade).unwrap_or_default();
    if s.is_some() {
        crate::polish::entered(o);
    }
    // A dying branch has already let go of input. Its own children
    // leave with it. A surviving visual guest still changes scenes.
    for child in item::present_children(o) {
        if !item::ends_with(&child, o) {
            enter(&child, s);
        }
    }
    item::tell(o, Change::Scene);
    if o.is_listened(i::WINDOW_CHANGED) {
        o.emit(i::WINDOW_CHANGED, &[s.and_then(Scene::window_object).map_or(Value::Null, Value::Object)]);
    }
}

/// The item can't be seen or used any more, or it can again.
pub(crate) fn usable_changed(o: &Obj) {
    let Some(s) = of(o) else { return };
    if !o.flag(i::VISIBLE) || !o.flag(i::ENABLED) {
        s.let_go(o, false);
    }
}

/// `at` is in the tree under `top`.
pub fn is_within(at: &Obj, top: &Obj) -> bool {
    std::iter::successors(Some(at.clone()), item::parent_item).any(|o| o == *top)
}

/// For the items under `root` once the scale of their window changed.
fn rescaled(root: &Obj) {
    crate::rectangle::rescaled(root);
    crate::image::rescaled(root);
    crate::canvas::rescaled(root);
    for child in item::children(root) {
        rescaled(&child)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dux_scene::{Cmd, DisplayList};

    fn rects(l: &DisplayList) -> usize {
        let one = |c: &Cmd| match c {
            Cmd::List(l) | Cmd::Child { list: l, .. } => rects(l),
            c => usize::from(matches!(c, Cmd::Rect(_))),
        };
        l.cmds.iter().map(one).sum()
    }

    #[test]
    fn backdrop_clear_preserves_the_original_scene_and_later_draws() {
        let w = crate::fixture::create(
            r#"import QtQuick
            Window {
                visible: true
                color: "transparent"
                Item {
                    anchors.fill: parent
                    opacity: 0.5
                    Rectangle { anchors.fill: parent; color: "red"; opacity: 0.5 }
                    Rectangle { width: 10; height: 10 }
                }
            }"#,
        );
        let s = crate::window::scene_of(&w).unwrap();
        s.set_size(Size::new(200., 100.));
        let f = s.frame(Instant::now()).unwrap();
        assert_eq!(f.clear, dux_scene::Color::rgba(1., 0., 0., 0.25));
        assert_eq!(rects(&f.list), 1);
        assert_eq!(rects(&s.draw().list), 2);
    }

    #[test]
    fn partial_backdrops_still_draw_over_transparency() {
        macro_rules! window {
            ($extra:literal) => {
                concat!("import QtQuick\nWindow { visible: true; color: 'transparent'; Rectangle { width: 200; height: 100; ", $extra, " } }")
            };
        }
        for extra in [
            window!("radius: 8"),
            window!("border.width: 2"),
            window!("x: 1"),
            window!("antialiasing: true"),
            window!("layer.enabled: true; layer.textureSize: Qt.size(20, 10)"),
        ] {
            let w = crate::fixture::create(extra);
            let s = crate::window::scene_of(&w).unwrap();
            s.set_size(Size::new(200., 100.));
            assert_eq!(s.frame(Instant::now()).unwrap().clear.a, 0., "{extra}");
        }
    }

    #[test]
    fn a_window_draws_its_content_item_as_opaque_as_that_is() {
        let w = crate::fixture::create("import QtQuick\nWindow { visible: true; Rectangle { width: 9; height: 9 } }");
        let s = crate::window::scene_of(&w).unwrap();
        s.set_size(Size::new(200., 100.));
        s.frame(Instant::now()).unwrap();
        s.content().set(i::OPACITY, 0.);
        assert_eq!(rects(&s.frame(Instant::now()).unwrap().list), 0);
        s.content().set(i::OPACITY, 0.5);
        let f = s.frame(Instant::now()).unwrap();
        assert!(matches!(f.list.cmds[..], [Cmd::Child { opacity: 0.5, .. }]));
    }

    #[test]
    fn what_is_under_a_point_goes_with_the_content_item() {
        let w = crate::fixture::create(
            "import QtQuick
            Window { visible: true; property int clicks: 0; MouseArea { width: 9; height: 9; onClicked: clicks++ } }",
        );
        let s = crate::window::scene_of(&w).unwrap();
        s.set_size(Size::new(200., 100.));
        s.content().set(i::X, 50.);
        let click = |x| {
            let (pos, button, modifiers, time_ms) =
                (Point::new(x, 5.), dux_scene::Button::LEFT, dux_scene::Modifiers(0), 1);
            s.input(&InputEvent::PointerPress { pos, button, modifiers, time_ms });
            s.input(&InputEvent::PointerRelease { pos, button, modifiers, time_ms });
            w.get_named("clicks").unwrap().number()
        };
        assert_eq!([5., 55.].map(click), [0., 1.]);
    }

    #[test]
    fn draws_when_something_changed() {
        let w = crate::fixture::create("import QtQuick\nWindow { visible: true; Rectangle { anchors.fill: parent } }");
        let s = crate::window::scene_of(&w).unwrap();
        s.set_size(Size::new(200.0, 100.0));
        let f = s.frame(Instant::now()).unwrap();
        assert_eq!((rects(&f.list), f.size), (1, Size::new(200.0, 100.0)));
        assert!(s.frame(Instant::now()).is_none());
        s.set_size(Size::new(300.0, 100.0));
        assert!(s.frame(Instant::now()).is_some());
    }
}
