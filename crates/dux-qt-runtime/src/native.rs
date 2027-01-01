mod access;
mod bars;
pub use bars::register_scroller;
mod drags;
mod element;
mod handles;
pub use handles::{QmlProperty, singleton};
mod input;
mod layer;
mod model;
pub use dux_scene::{LayerSpec, Point, Rect, Screen, Size};
pub use layer::Layer;
pub(crate) use layer::{Factory, Layers};
mod pictures;
mod qml_rows;
mod rows;
mod state;
mod still;
#[cfg(feature = "surfaces")]
mod surfaces;
#[cfg(feature = "surfaces")]
pub use surfaces::Surfaces;
mod theme;
mod updates;
pub use dux_native::{Theme, WrappedText, text_style, wrapped_text};
pub use dux_quick::host::text as text_engine;
pub use dux_scene::{FontSpec, TextEngine};
pub use theme::{register_theme, theme_for};
pub use updates::{Io, Mailbox, Publisher, Source as IoSource, WeakMailbox, io, subscribe};

pub use dux_engine as engine;
pub use dux_native_derive::{QmlObject, QmlRow, QmlView};
pub use dux_quick::item::{ITEM, item::ACTIVE_FOCUS_ON_TAB};
pub use dux_scene::Color;
pub use dux_shell::has_icon;
pub use element::QmlElement;
pub use model::{QmlFunction, QmlModel};
pub use pictures::Pictures;
pub use qml_rows::{QmlLazy, QmlRows};
pub use rows::{Row, Rows};
pub use state::{Events, Property, Record, color};

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::marker::PhantomData;
use std::rc::Rc;
use std::time::Duration;

use dux_engine::{Native, Obj, Slot, Value, WeakObj};
use dux_native::Tree;
use dux_quick::item::{self, Change, Visual};
use dux_quick::scene::{self, SceneChange, WeakScene};
use dux_quick::{clock, host, polish};
use dux_rune::text::RuneText;
use dux_scene::{Cmd, DisplayList};

pub use dux_native::rune;
#[doc(hidden)]
/// Loads what the first native window needs, on other threads.
pub fn ahead() {
    // A sandboxed worker shows none of them, and has to confine itself before it has threads.
    #[cfg(target_os = "linux")]
    if crate::sandboxed::is_meant(&std::env::args().collect::<Vec<_>>()) {
        return;
    }
    dux_rune::render::native_ahead();
}
use rune::{Cx, El};

pub trait View: 'static {
    /// A pure view of the item's properties, with no input, retained state or transitions across changes.
    const SNAPSHOT: bool = false;
    /// A property-driven button with one hit target covering the item and no state between interactions.
    const SNAPSHOT_BUTTON: bool = false;

    /// Property changes show their result at once. For delegates, which a list hands another row.
    const INSTANT: bool = false;

    /// How far a notch of the wheel scrolls, in pixels.
    const NOTCH: f64 = 72.;

    /// Whether `ticked` runs on each frame.
    const TICKS: bool = false;

    /// The keys of the lists that show the app's scroll bars.
    const SCROLL_BARS: &'static [&'static str] = &[];

    const THEME: Option<Slot> = None;

    /// The signal that hands tooltips to QML instead of drawing them.
    const HELP: Option<dux_engine::SigId> = None;

    /// It shows what a Rune app opened instead of a view of its own.
    #[doc(hidden)]
    const HOSTS: bool = false;

    fn reduced_motion(&self) -> bool {
        false
    }

    /// Tells whether the view has to draw again. `tx.wake_after` asks for another frame.
    fn ticked(&mut self, _tx: &mut rune::Tx) -> bool {
        false
    }

    fn new(item: &Obj) -> Self;
    fn view(&self, cx: &mut Cx<Self>) -> El
    where
        Self: Sized;
    fn window_closed(_item: &Obj) {}
    fn changed(&mut self, _item: &Obj, _slot: Slot) {}
    fn events(&mut self) -> Events {
        Events::default()
    }
    fn dark(&self) -> bool {
        false
    }
}

thread_local!(static IS_MIRRORED: Cell<bool> = const { Cell::new(false) });

fn directed<S: View>(state: &S, cx: &mut Cx<S>) -> El {
    let mut view = state.view(cx);
    if S::INSTANT && view.hover_within_curves().is_none() {
        view = view.hover_motion_within(rune::Curve::Instant, rune::Curve::Instant);
    }
    if IS_MIRRORED.get() { view.dir(rune::Direction::Rtl) } else { view }
}

struct RestingFocus {
    path: String,
    ring: bool,
}

pub struct Mount<S: 'static> {
    origin: &'static std::panic::Location<'static>,
    failed: Cell<bool>,
    theme: Cell<Option<Rc<dux_engine::binding::Binding>>>,
    tree: RefCell<Option<Tree<S>>>,
    still: still::Still<S>,
    dispatching: Cell<bool>,
    pending: RefCell<std::collections::VecDeque<Slot>>,
    parts: Rc<element::Parts>,
    bars: bars::Bars,
    relayout: Cell<bool>,
    hovering: Cell<bool>,
    access: RefCell<Option<Box<dux_scene::AccessTree>>>,
    fingers: Cell<usize>,
    buttons: Cell<u32>,
    resting_focus: Cell<Option<RestingFocus>>,
    paint: RefCell<Option<Cmd>>,
    tick: Cell<Option<std::time::Instant>>,
    measure: Cell<bool>,
    is_asking: Cell<bool>,
    is_mirrored: Cell<bool>,
    help: RefCell<Option<dux_native::Help>>,
    clock: Cell<Option<clock::Subscription>>,
    timer: Cell<Option<u64>>,
    scene: Cell<Option<(WeakScene, u64)>>,
}

struct Draw<S>(PhantomData<S>);

impl<S: View> Mount<S> {
    #[doc(hidden)]
    pub fn guard<T: Default>(o: &Obj, run: impl FnOnce() -> T) -> T {
        let mount = Self::of(o);
        if mount.failed.get() || o.is_ending() {
            return T::default();
        }
        let panic = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)) {
            Ok(value) => return value,
            Err(panic) => panic,
        };
        let reason = panic
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| panic.downcast_ref::<&str>().copied())
            .unwrap_or("unknown panic");
        mount.fail(o, &format!("panicked: {reason}"));
        T::default()
    }

    #[cold]
    fn fail(&self, o: &Obj, reason: &str) {
        self.failed.set(true);
        self.detach();
        self.stop(o);
        self.theme.take();
        self.access.take();
        self.paint.take();
        self.dispatching.set(false);
        self.pending.take();
        self.tree.take();
        self.still_drop();
        if o.is_ending() {
            return;
        }
        self.place(o, Size::default(), Vec::new());
        o.set(item::item::VISIBLE, false);
        item::update(o);
        o.warn(&format!("native view {} {reason} ({})", o.ty().class.name, self.origin));
    }

    #[track_caller]
    pub fn create() -> Rc<Self> {
        Rc::new(Self {
            origin: std::panic::Location::caller(),
            failed: Cell::default(),
            theme: Cell::default(),
            tree: RefCell::default(),
            still: still::Still::default(),
            dispatching: Cell::default(),
            pending: RefCell::default(),
            parts: Rc::default(),
            bars: bars::Bars::default(),
            relayout: Cell::default(),
            hovering: Cell::default(),
            access: RefCell::default(),
            fingers: Cell::default(),
            buttons: Cell::default(),
            resting_focus: Cell::default(),
            paint: RefCell::default(),
            tick: Cell::default(),
            measure: Cell::new(true),
            is_asking: Cell::default(),
            is_mirrored: Cell::default(),
            help: RefCell::default(),
            clock: Cell::default(),
            timer: Cell::default(),
            scene: Cell::default(),
        })
    }

    /// Update a live view from a QML method. Deliver any events after the frame.
    pub fn update(o: &Obj, change: impl FnOnce(&mut S, &mut rune::Tx)) -> bool {
        let Some(mount) = o.state::<Self>() else { return false };
        if S::SNAPSHOT || S::SNAPSHOT_BUTTON || o.is_ending() {
            return false;
        }
        Self::guard(o, || {
            if mount.with_tree(o, |tree| tree.update(change)).is_none() {
                return false;
            }
            mount.measure.set(true);
            mount.schedule(o);
            true
        })
    }

    /// Read a live view's state from a QML method. `None` inside the view's own handlers.
    pub fn inspect<T>(o: &Obj, look: impl FnOnce(&S) -> T) -> Option<T> {
        let mount = o.state::<Self>()?;
        Self::guard(o, || mount.tree.borrow().as_ref().map(|tree| look(tree.state())))
    }

    /// Where the last frame drew the element with this key, in the view's coordinates.
    pub fn place_of(o: &Obj, key: &str) -> Option<Rect> {
        o.state::<Self>()?.tree.borrow().as_ref()?.place_of(key)
    }

    fn of(o: &Obj) -> &Self {
        o.state::<Self>().expect("native view")
    }

    fn detach(&self) {
        if let Some((weak, id)) = self.scene.take()
            && let Some(scene) = weak.upgrade()
        {
            scene.unwatch(id);
        }
    }

    fn attach(&self, o: &Obj) {
        self.detach();
        let Some(scene) = scene::of(o) else { return self.stop(o) };
        let weak = o.downgrade();
        let id = scene.watch(move |_, change| {
            if matches!(change, SceneChange::Scale | SceneChange::Visibility)
                && let Some(o) = weak.upgrade()
            {
                Self::of(&o).schedule(&o);
            }
        });
        self.scene.set(Some((scene.downgrade(), id)));
        self.schedule(o);
    }

    fn stop(&self, o: &Obj) {
        self.clock.take();
        if let Some(id) = self.timer.take() {
            o.engine().cancel(id);
        }
    }

    fn schedule(&self, o: &Obj) {
        if self.failed.get() || o.is_ending() {
            return;
        }
        if o.flag(item::item::VISIBLE) && scene::of(o).is_some_and(|s| s.is_visible()) {
            if self.is_still() {
                self.still_wait(o);
            }
            polish::request(o);
        } else {
            self.stop(o);
            self.hand_help(o, None);
        }
    }

    fn hand_help(&self, o: &Obj, help: Option<dux_native::Help>) {
        let Some(signal) = S::HELP else { return };
        if *self.help.borrow() == help {
            return;
        }
        self.help.replace(help.clone());
        let (text, over) = help.map_or_else(Default::default, |h| (h.text, h.over));
        let [x, y, w, h] = [over.x, over.y, over.w, over.h].map(Value::Number);
        o.emit(signal, &[Value::str(&text), x, y, w, h]);
    }

    fn mirror(&self, o: &Obj) {
        let is_mirrored = dux_quick::attached::mirrored(o);
        if self.is_mirrored.replace(is_mirrored) == is_mirrored {
            return;
        }
        self.measure.set(true);
        self.still_drop();
        self.with_tree(o, |tree| tree.update(|_, tx| tx.instant()));
    }

    fn redraw(o: &Obj) {
        let mount = Self::of(o);
        Self::guard(o, || {
            mount.still_redraw();
            mount.with_tree(o, |tree| tree.update(|_, tx| tx.instant()));
            mount.schedule(o);
        });
    }

    fn resources(o: &Obj) -> Rc<RuneText> {
        let resources: Rc<dyn Any> = host::text(o.engine()).expect("native views require a host");
        resources.downcast().expect("native views require RuneText")
    }

    fn waker(o: &Obj) -> impl Fn() + 'static {
        let weak = o.downgrade();
        move || {
            let Some(o) = weak.upgrade() else { return };
            if Self::of(&o).is_still() {
                Self::of(&o).still_wait(&o);
            }
            polish::request(&o);
        }
    }

    fn create_tree(&self, o: &Obj) {
        if S::HOSTS {
            return;
        }
        let state = S::new(o);
        let dark = state.dark();
        let mut tree = Tree::new(Self::resources(o), state, directed::<S>, dark, Self::waker(o));
        if S::HELP.is_some() {
            tree.hand_help();
        }
        if S::INSTANT {
            tree.land_notches();
        }
        if S::TICKS {
            tree.tick_with(|state, _, tx| {
                let has_changed = state.ticked(tx);
                if has_changed && S::INSTANT {
                    tx.instant();
                }
                has_changed
            });
        }
        if S::THEME.is_some() {
            Self::appearance(&mut tree);
        }
        if !o.is_ending() && !self.failed.get() {
            self.tree.replace(Some(tree));
        }
    }

    fn appearance(tree: &mut Tree<S>) {
        tree.appearance(tree.state().dark(), tree.state().reduced_motion());
    }

    fn with_tree<T>(&self, o: &Obj, run: impl FnOnce(&mut Tree<S>) -> T) -> Option<T> {
        let mut tree = self.tree.take()?;
        self.dispatching.set(true);
        let outer = IS_MIRRORED.replace(self.is_mirrored.get());
        let result = run(&mut tree);
        IS_MIRRORED.set(outer);
        while !o.is_ending() && !self.failed.get() {
            let next = self.pending.borrow_mut().pop_front();
            let Some(slot) = next else { break };
            Self::notify(&mut tree, o, slot);
        }
        self.dispatching.set(false);
        if o.is_ending() || self.failed.get() {
            return None;
        }
        self.tree.replace(Some(tree));
        Some(result)
    }

    fn notify(tree: &mut Tree<S>, o: &Obj, slot: Slot) {
        if S::INSTANT {
            tree.update(|state, tx| {
                tx.instant();
                state.changed(o, slot);
            });
        } else {
            tree.change(|state| state.changed(o, slot));
        }
        if S::THEME == Some(slot) && !o.is_ending() {
            Self::appearance(tree);
        }
    }

    fn property_changed(&self, o: &Obj, slot: Slot) {
        self.measure.set(true);
        if self.dispatching.get() {
            self.pending.borrow_mut().push_back(slot);
        } else if self.is_still() {
            self.still_changed(o, slot);
        } else {
            self.with_tree(o, |tree| Self::notify(tree, o, slot));
        }
        self.schedule(o);
    }

    fn advance(&self, o: &Obj) {
        Self::guard(o, || self.draw(o));
    }

    fn frame(&self, o: &Obj) -> Option<dux_native::Frame> {
        match self.with_tree(o, Tree::frame)? {
            Ok(frame) => Some(frame),
            Err(error) => {
                self.fail(o, &error);
                None
            }
        }
    }

    fn revive(&self, o: &Obj) {
        if (S::SNAPSHOT || S::SNAPSHOT_BUTTON) && self.tree.borrow().is_none() {
            self.create_tree(o);
        }
    }

    fn room(o: &Obj, measure: bool) -> Size {
        let rect = item::local_rect(o);
        Size::new(
            if !measure || item::has_width(o) { rect.w.max(0.) } else { 16384. },
            if !measure || item::has_height(o) { rect.h.max(0.) } else { 16384. },
        )
    }

    /// Goes on to `now` in this size, and returns the size that the view asks for.
    fn step(&self, o: &Obj, now: std::time::Instant, size: Size, scale: f64) -> Option<Size> {
        self.with_tree(o, |tree| {
            tree.reserve_slots(self.parts.made());
            if self.relayout.replace(false) {
                tree.update(|_, tx| tx.instant());
            }
        });
        self.step_with_rows(o, now, size, scale)
    }

    fn asked_size(&self, o: &Obj, scale: f64) -> Option<Size> {
        if self.is_still()
            && let Some(size) = self.still_size(o, scale)
        {
            return Some(size);
        }
        self.revive(o);
        self.step(o, clock::now(o.engine()), Self::room(o, true), scale)
    }

    /// Set the implicit size now, as `forceLayout()` does for a positioner. Works before the item has a window.
    pub fn force_layout(o: &Obj) {
        let Some(mount) = o.state::<Self>() else { return };
        if mount.dispatching.get() {
            return;
        }
        Self::guard(o, || {
            let scale = scene::of(o).map_or(1., |s| s.scale());
            let Some(implicit) = mount.asked_size(o, scale) else { return };
            mount.measure.set(true);
            item::set_implicit_size(o, implicit.w, implicit.h);
            mount.schedule(o);
        });
    }

    #[cfg(test)]
    fn is_resting(o: &Obj) -> bool {
        o.state::<Self>().is_none_or(|mount| {
            let clock = mount.clock.take();
            let resting = clock.is_none();
            mount.clock.set(clock);
            resting
        })
    }

    fn draw(&self, o: &Obj) {
        if self.dispatching.get() {
            return;
        }
        self.stop(o);
        let Some(scene) = scene::of(o) else { return };
        if !scene.is_visible() || !o.flag(item::item::VISIBLE) {
            return;
        }
        self.mirror(o);
        if self.is_still() && self.draw_still(o, scene.scale()) {
            return;
        }
        self.revive(o);
        let now = self.tick.take().unwrap_or_else(|| clock::now(o.engine()));
        let measure = self.measure.replace(false);
        let size = Self::room(o, measure);
        let Some(implicit) = self.step(o, now, size, scene.scale()) else { return };
        self.ask(o, implicit);
        if o.is_ending() {
            return;
        }
        let rect = item::local_rect(o);
        if rect.w != size.w || rect.h != size.h {
            let size = Size::new(rect.w.max(0.), rect.h.max(0.));
            if self.step_with_rows(o, now, size, scene.scale()).is_none() {
                return;
            }
        }
        let Some(frame) = self.frame(o) else { return };
        let Some(events) = self.with_tree(o, |tree| tree.drain(S::events)) else { return };
        let idle_button = S::SNAPSHOT_BUTTON
            && !self.hovering.get()
            && (self.fingers.get(), self.buttons.get()) == (0, 0)
            && scene.focus_item().as_ref() != Some(o);
        if (S::SNAPSHOT || idle_button) && !frame.motion && frame.wake.is_none() {
            if self.access.borrow().is_some() {
                self.capture_access();
            }
            self.tree.take();
        }
        self.place(o, Size::new(rect.w, rect.h), frame.insertions);
        if o.is_ending() || self.failed.get() {
            return;
        }
        self.show(o, frame.paint);
        let weak = o.downgrade();
        let wake = move |time| {
            if let Some(o) = weak.upgrade() {
                Self::of(&o).tick.set(time);
                polish::request(&o);
            }
        };
        if frame.motion || frame.wake == Some(Duration::ZERO) {
            self.clock.set(Some(clock::subscribe(o.engine(), move |time| wake(Some(time)))));
        } else if let Some(delay) = frame.wake {
            self.timer.set(Some(o.engine().after(delay, move || wake(None))));
        }
        self.hand_help(o, frame.help);
        self.follow_focus(o, &scene);
        #[cfg(feature = "surfaces")]
        surfaces::tell(o);
        self.follow_lists(o);
        events.deliver(o);
    }
}

impl<S: View> Mount<S> {
    fn ask(&self, o: &Obj, implicit: Size) {
        self.is_asking.set(true);
        item::set_implicit_size(o, implicit.w, implicit.h);
        self.is_asking.set(false);
    }

    fn show(&self, o: &Obj, paint: Cmd) {
        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        if self.paint.borrow().is_none() {
            crate::generation::first_native_frame(o.engine());
        }
        self.paint.replace(Some(paint));
        item::update(o);
    }
}

impl<S: View> Native for Mount<S> {
    fn begin(&self, o: &Obj) {
        item::set_visual(o, &Draw::<S>(PhantomData));
        if !S::SNAPSHOT {
            scene::set_input(o, &Draw::<S>(PhantomData));
            scene::set_buttons(o, u32::MAX);
            scene::set_hovers(o, true);
            scene::set_touch(o, true);
            scene::set_drops(o, true);
        }
        item::watch(o, |o, change| match change {
            Change::Scene => Self::of(o).attach(o),
            Change::Visible => Self::of(o).schedule(o),
            Change::Geometry(old) => {
                let rect = item::local_rect(o);
                let is_resized = old.w != rect.w || old.h != rect.h;
                if is_resized && !Self::of(o).is_asking.get() {
                    Self::of(o).schedule(o);
                }
            }
            _ => {}
        });
    }

    fn complete(&self, o: &Obj) {
        Self::guard(o, || {
            if let Some(slot) = S::THEME {
                self.theme.set(Some(theme::watch(o, slot, move |o| {
                    Self::guard(o, || Self::of(o).property_changed(o, slot));
                })));
            }
            if !S::SNAPSHOT && !S::SNAPSHOT_BUTTON {
                self.create_tree(o);
            }
            #[cfg(feature = "surfaces")]
            surfaces::begin(o);
            if !o.is_ending() {
                self.attach(o);
            }
        });
    }

    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        let is_the_views = (item::ITEM.slot_count()..o.ty().class.slot_count()).contains(&slot);
        if !is_the_views || S::THEME == Some(slot) {
            return;
        }
        Self::guard(o, || self.property_changed(o, slot));
    }

    fn leaving(&self, o: &Obj) {
        self.detach();
        self.stop(o);
        let _tree = self.tree.take();
        #[cfg(feature = "surfaces")]
        surfaces::leave(o, _tree);
        self.still_drop();
        self.theme.take();
        self.access.take();
        self.pending.take();
        self.parts.clear();
        self.bars.clear();
    }
}

impl<S: View> Visual for Draw<S> {
    fn accessibility(&self, o: &Obj) -> Option<dux_scene::AccessTree> {
        Mount::<S>::guard(o, || Mount::<S>::of(o).accessibility(o))
    }

    fn access_action(&self, o: &Obj, local: u64, action: &dux_scene::AccessAction) {
        Mount::<S>::guard(o, || Mount::<S>::of(o).act(o, local, action));
    }

    fn polish(&self, o: &Obj) {
        Mount::<S>::of(o).advance(o);
    }

    fn paint(&self, o: &Obj, list: &mut DisplayList) {
        list.cmds.extend(Mount::<S>::of(o).paint.borrow().iter().cloned());
    }
}

#[cfg(test)]
mod tests;
