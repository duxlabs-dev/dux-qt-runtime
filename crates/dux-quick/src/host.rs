//! What the runtime gives the items of an engine to work with.

use std::cell::RefCell;
use std::rc::Rc;

use dux_engine::{Engine, Font, Obj, WeakObj};
use dux_scene::{AppEvent, FontSpec, Platform, TextEngine};

use crate::window;

#[derive(Clone)]
struct Listener {
    of: Option<WeakObj>,
    hear: Rc<dyn Fn(&AppEvent)>,
}

/// Application metadata supplied by the embedding program.
#[derive(Default)]
pub struct Application {
    pub name: String,
    pub display_name: String,
    pub version: String,
    pub organization: String,
    pub domain: String,
    pub font: FontSpec,
    /// None selects the system locale’s writing direction.
    pub right_to_left: Option<bool>,
}

/// Install with [`Engine::provide`] before [`crate::register`]. Without one, as in most tests, items have no windows and text has no size.
pub struct Host {
    pub application: Application,
    pub platform: Rc<dyn Platform>,
    pub text: Rc<dyn TextEngine>,
    listeners: RefCell<Vec<Listener>>,
    pub(crate) paste_fields: RefCell<Vec<WeakObj>>,
    /// Those opened so far, in that order.
    windows: RefCell<Vec<WeakObj>>,
    last_closed: RefCell<Vec<Rc<dyn Fn()>>>,
    let_go: RefCell<Vec<Rc<dyn Fn()>>>,
}

impl Host {
    pub fn new(platform: Rc<dyn Platform>) -> Self {
        dux_engine::valuetype::set_logical_dpi(platform.logical_dpi());
        let text = platform.text();
        let application = Application { font: platform.application_font(), ..Default::default() };
        let points = f64::from(application.font.pixel_size) * 72.0 / platform.logical_dpi();
        let base = Font { points: Some(points), ..application.font.clone().into() };
        dux_engine::valuetype::set_base_font(base);
        Self {
            application,
            platform,
            text,
            listeners: RefCell::default(),
            paste_fields: RefCell::default(),
            windows: RefCell::default(),
            last_closed: RefCell::default(),
            let_go: RefCell::default(),
        }
    }

    /// Hears of screens, the colour scheme, tray icons and menus for as long as the engine lives.
    pub fn on_event(&self, f: impl Fn(&AppEvent) + 'static) {
        self.listeners.borrow_mut().push(Listener { of: None, hear: Rc::new(f) });
    }

    /// The same for as long as `o` lives.
    pub fn on_event_of(&self, o: &Obj, f: impl Fn(&Obj, &AppEvent) + 'static) {
        let weak = o.downgrade();
        let hear = move |event: &AppEvent| {
            if let Some(o) = weak.upgrade() {
                f(&o, event)
            }
        };
        self.listeners.borrow_mut().push(Listener { of: Some(o.downgrade()), hear: Rc::new(hear) });
    }

    /// The runtime passes on what the platform told it.
    pub fn tell(&self, event: &AppEvent) {
        if matches!(event, AppEvent::ClipboardChanged) {
            self.clipboard_changed();
        }
        self.listeners.borrow_mut().retain(|l| l.of.as_ref().is_none_or(|o| o.upgrade().is_some()));
        let all = self.listeners.borrow().clone();
        all.iter().for_each(|l| (l.hear)(event));
    }

    pub(crate) fn clipboard_changed(&self) {
        let fields = self.paste_fields.borrow().clone();
        for field in fields.iter().filter_map(WeakObj::upgrade) {
            crate::field::update_paste(&field);
        }
    }

    pub(crate) fn opened(&self, window: &Obj) {
        let mut all = self.windows.borrow_mut();
        all.retain(|w| w.upgrade().is_some_and(|w| w != *window));
        all.push(window.downgrade());
    }

    fn shown(&self) -> Vec<Obj> {
        let all: Vec<_> = self.windows.borrow().iter().filter_map(WeakObj::upgrade).collect();
        all.into_iter().filter(window::is_shown).collect()
    }

    /// Asks every window to close, until one stays: whether none did.
    pub fn close_windows(&self) -> bool {
        self.shown().iter().all(|w| w.is_destroyed() || window::close(w))
    }

    /// Runs `f` whenever a window was closed and no other is shown.
    pub fn on_last_closed(&self, f: impl Fn() + 'static) {
        self.last_closed.borrow_mut().push(Rc::new(f));
    }

    /// Runs `f` whenever an image shows something else than a large picture. The renderer keeps its texture for some
    /// frames, which can be hours where nothing moves.
    pub fn on_large_let_go(&self, f: impl Fn() + 'static) {
        self.let_go.borrow_mut().push(Rc::new(f));
    }

    pub(crate) fn large_let_go(&self) {
        let all = self.let_go.borrow().clone();
        all.iter().for_each(|f| f());
    }

    pub(crate) fn closed(&self) {
        if self.shown().iter().all(window::is_secondary) {
            let all = self.last_closed.borrow().clone();
            all.iter().for_each(|f| f());
        }
    }
}

pub fn platform(e: &Engine) -> Option<Rc<dyn Platform>> {
    Some(e.provided::<Host>()?.platform.clone())
}

pub fn text(e: &Engine) -> Option<Rc<dyn TextEngine>> {
    Some(e.provided::<Host>()?.text.clone())
}

/// Names a tray icon or a menu to the platform. Two engines can hold objects with the same local id while reloading.
pub fn platform_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}
