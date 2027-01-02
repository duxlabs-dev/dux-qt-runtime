//! Windows asked for before AppKit is up.
//!
//! AppKit's start waits for other processes most of the time, and only the main thread can go through it. A thread
//! asks the slowest of them ahead, while the main thread runs the app's start. Until its windows can be made, these
//! stand in for them.

use std::any::Any;
use std::cell::{OnceCell, RefCell};
use std::rc::Rc;

use dux_scene::{
    AccessTree, CursorShape, DragSpec, ImeState, LayerSpec, Point, PopupAnchor, Rect, Size, Window, WindowEvent,
    WindowHandler, WindowSpec, WindowState,
};

use super::RunePlatform;
use super::window::MacWindow;
use crate::native_window::first_size;

type Told = Box<dyn FnOnce(&MacWindow)>;

pub(crate) struct EarlyWindow {
    id: u64,
    /// As it was asked for, with what was set since.
    spec: RefCell<WindowSpec>,
    handler: Rc<dyn WindowHandler>,
    scale: f64,
    /// What the real one is told once it is there.
    told: RefCell<Vec<Told>>,
    real: OnceCell<Rc<MacWindow>>,
}

impl std::fmt::Debug for EarlyWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EarlyWindow").field("id", &self.id).field("real", &self.real).finish_non_exhaustive()
    }
}

impl EarlyWindow {
    pub fn new(id: u64, spec: WindowSpec, handler: Rc<dyn WindowHandler>, scale: f64) -> Rc<Self> {
        let (spec, told) = (RefCell::new(spec), RefCell::default());
        Rc::new(Self { id, spec, handler, scale, told, real: OnceCell::new() })
    }

    /// Makes the window. From outside any call of the app's.
    pub fn arrive(&self, platform: &RunePlatform) {
        let made = platform.make(self.id, &self.spec.borrow(), self.handler.clone());
        let w = match made {
            Ok(w) => w,
            Err(e) => {
                platform.complain(&e);
                return self.handler.event(WindowEvent::Closed);
            }
        };
        _ = self.real.set(w.clone());
        self.told.take().into_iter().for_each(|tell| tell(&w));
        if w.scale() != self.scale {
            self.handler.event(WindowEvent::ScaleChanged(w.scale()));
        }
        // Nobody could say it before.
        if let Some(at) = w.position() {
            self.handler.event(WindowEvent::Moved(at));
        }
    }

    fn tell(&self, what: impl FnOnce(&MacWindow) + 'static) {
        match self.real.get() {
            Some(w) => what(w),
            None => self.told.borrow_mut().push(Box::new(what)),
        }
    }

    /// Changes what the window is made with, or tells the one that is there.
    fn set(&self, spec: impl FnOnce(&mut WindowSpec), real: impl FnOnce(&MacWindow)) {
        match self.real.get() {
            Some(w) => real(w),
            None => spec(&mut self.spec.borrow_mut()),
        }
    }
}

impl Window for EarlyWindow {
    fn id(&self) -> u64 {
        self.id
    }

    fn show(&self) {
        self.tell(|w| w.show());
    }

    fn hide(&self) {
        self.tell(|w| w.hide());
    }

    fn close(&self) {
        self.tell(|w| w.close());
    }

    fn request_frame(&self) {
        // The first one is drawn unasked.
        if let Some(w) = self.real.get() {
            w.request_frame();
        }
    }

    fn scale(&self) -> f64 {
        self.real.get().map_or(self.scale, |w| w.scale())
    }

    fn size(&self) -> Size {
        self.real.get().map_or_else(|| first_size(&self.spec.borrow()), |w| w.size())
    }

    fn set_size(&self, size: Size) {
        self.set(|s| s.size = size, |w| w.set_size(size));
    }

    fn set_limits(&self, min: Size, max: Size) {
        self.set(|s| (s.min, s.max) = (min, max), |w| w.set_limits(min, max));
    }

    fn position(&self) -> Option<Point> {
        self.real.get()?.position()
    }

    fn set_position(&self, to: Point) {
        self.tell(move |w| w.set_position(to));
    }

    fn set_title(&self, title: &str) {
        self.set(|s| s.title = title.into(), |w| w.set_title(title));
    }

    fn set_state(&self, state: WindowState) {
        self.set(|s| s.state = state, |w| w.set_state(state));
    }

    fn set_cursor(&self, cursor: CursorShape) {
        self.tell(move |w| w.set_cursor(cursor));
    }

    fn activate(&self) {
        self.tell(|w| w.activate());
    }

    fn start_move(&self) {
        self.tell(|w| w.start_move());
    }

    fn start_resize(&self, edges: u32) {
        self.tell(move |w| w.start_resize(edges));
    }

    fn set_decorations(&self, on: bool) {
        self.tell(move |w| w.set_decorations(on));
    }

    fn set_input_region(&self, region: Option<Vec<Rect>>) {
        self.tell(move |w| w.set_input_region(region));
    }

    fn set_opaque_region(&self, region: Option<Vec<Rect>>) {
        self.tell(move |w| w.set_opaque_region(region));
    }

    fn set_blur_region(&self, region: Option<Vec<Rect>>) {
        self.tell(move |w| w.set_blur_region(region));
    }

    fn set_layer(&self, spec: &LayerSpec) {
        let spec = spec.clone();
        self.tell(move |w| w.set_layer(&spec));
    }

    fn reposition_popup(&self, anchor: PopupAnchor, size: Size) {
        self.tell(move |w| w.reposition_popup(anchor, size));
    }

    fn set_popup_grab(&self, grab: bool, press: Option<u64>) {
        self.tell(move |w| w.set_popup_grab(grab, press));
    }

    fn set_ime(&self, state: Option<ImeState>) {
        self.tell(move |w| w.set_ime(state));
    }

    fn set_accessibility(&self, tree: Rc<AccessTree>) {
        self.tell(move |w| w.set_accessibility(tree));
    }

    fn start_drag(&self, drag: DragSpec) {
        self.tell(move |w| w.start_drag(drag));
    }

    fn as_any(&self) -> &dyn Any {
        match self.real.get() {
            Some(w) => &**w,
            None => self,
        }
    }
}
