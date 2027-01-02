//! A desktop without a screen, for windows in cases: as Qt's offscreen platform, which the cases were recorded on.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::text::RuneText;
use dux_scene::{
    AccessTree, App, AppEvent, Buffer, Clipboard, ClipboardKind, CursorShape, DragSpec, FileDialog, Frame, GraphicsApi,
    ImeState, InputEvent, LayerSpec, MenuItem, MenuPlace, Modifiers, Pixels, Platform, Point, PopupAnchor, Rect,
    Screen, ShaderMaker, Size, StyleHints, TextEngine, TrayIcon, Waker, Window, WindowEvent, WindowHandler, WindowRole,
    WindowSpec, WindowState,
};

const FRAME: Duration = Duration::from_millis(16);
/// Where Qt's offscreen platform puts windows, and its pointer.
const PLACE: Point = Point { x: 2.0, y: 2.0 };
const POINTER: Point = Point { x: 10.0, y: 10.0 };

enum What {
    Event(WindowEvent),
    /// The window that gets the keyboard takes it from the one that has it.
    Activate,
}

pub struct Desktop {
    me: Weak<Self>,
    text: Rc<dyn TextEngine>,
    scale: f64,
    name: String,
    api: GraphicsApi,
    clipboard: Rc<Memory>,
    selection: Rc<Memory>,
    windows: RefCell<Vec<Rc<Headless>>>,
    framed: Cell<bool>,
    queue: RefCell<VecDeque<(Rc<Headless>, What)>>,
    active: RefCell<Option<Rc<Headless>>>,
    next: Cell<u64>,
    exit: Cell<Option<i32>>,
    pub hints: Cell<StyleHints>,
    #[cfg(feature = "scroll-replay")]
    pub replay_screen: Cell<Size>,
    draw: RefCell<Option<Draw>>,
    renderer: Option<Rc<crate::Offscreen>>,
    checks: bool,
    drag: RefCell<Option<(Weak<Headless>, DragSpec)>>,
}

type Draw = Box<dyn Fn(&Frame, f64) -> Result<Pixels, String>>;

impl Desktop {
    /// Pictures of items come from here, instead of being empty.
    pub fn draw_with(&self, draw: impl Fn(&Frame, f64) -> Result<Pixels, String> + 'static) {
        *self.draw.borrow_mut() = Some(Box::new(draw));
    }

    /// What a window has given away, until [`Self::end_drag`].
    pub fn dragged(&self) -> Option<DragSpec> {
        self.drag.borrow().as_ref().map(|(_, d)| d.clone())
    }

    pub fn end_drag(&self, action: u32) {
        if let Some(w) = self.drag.take().and_then(|(w, _)| w.upgrade()) {
            w.later(What::Event(WindowEvent::DragFinished(action)));
        }
    }

    /// With the fonts in a folder.
    pub fn new(fonts: &Path) -> Rc<Self> {
        let text = Rc::new(RuneText::new());
        let mut files: Vec<_> = std::fs::read_dir(fonts).into_iter().flatten().flatten().map(|f| f.path()).collect();
        files.sort();
        for f in files.iter().filter(|f| f.extension().is_some_and(|e| e == "ttf")) {
            text.add_font_file(f).expect("the fonts of the cases can be read");
        }
        // Has each window's frames drawn as a window draws them, and compared with whole ones.
        if std::env::var_os("DUX_CHECK_DAMAGE").is_some() {
            let draw = Rc::new(crate::Offscreen::with_text(text.clone()));
            return Self::make(text, 1., GraphicsApi::Software, "", Some(draw), true);
        }
        Self::with_renderer(text, 1., GraphicsApi::Software)
    }

    pub fn with_renderer(text: Rc<dyn TextEngine>, scale: f64, api: GraphicsApi) -> Rc<Self> {
        Self::with_screen(text, scale, api, "")
    }

    /// A named virtual output for shells that ignore placeholder screens.
    pub fn with_screen(text: Rc<dyn TextEngine>, scale: f64, api: GraphicsApi, name: &str) -> Rc<Self> {
        Self::make(text, scale, api, name, None, false)
    }

    /// Offscreen application windows paint into a reusable target. Only explicit
    /// grabs read pixels back. Transcript tests can still run without a device.
    pub fn rendered(name: &str) -> Rc<Self> {
        let renderer = Rc::new(crate::Offscreen::default());
        let api = renderer.graphics_api();
        Self::make(
            renderer.text(),
            1.,
            api,
            name,
            (!matches!(api, GraphicsApi::Null | GraphicsApi::Unknown)).then_some(renderer),
            false,
        )
    }
    fn make(
        text: Rc<dyn TextEngine>,
        scale: f64,
        api: GraphicsApi,
        name: &str,
        renderer: Option<Rc<crate::Offscreen>>,
        checks: bool,
    ) -> Rc<Self> {
        Rc::new_cyclic(|me| Self {
            name: name.to_owned(),
            renderer,
            checks,
            scale,
            api,
            me: me.clone(),
            text,
            clipboard: Rc::default(),
            selection: Rc::default(),
            windows: RefCell::default(),
            framed: Cell::new(false),
            queue: RefCell::default(),
            active: RefCell::default(),
            next: Cell::default(),
            exit: Cell::default(),
            hints: Cell::new(StyleHints { hover_effects: Some(false), ..StyleHints::default() }),
            #[cfg(feature = "scroll-replay")]
            replay_screen: Cell::new(Size::new(800., 800.)),
            draw: RefCell::default(),
            drag: RefCell::default(),
        })
    }

    pub fn next_due(&self) -> Option<Instant> {
        if !self.queue.borrow().is_empty() {
            return Some(Instant::now());
        }
        self.windows.borrow().iter().filter(|w| w.shown.get()).filter_map(|w| w.frame_at.get()).min()
    }

    /// Delivers what windows asked for since the last turn.
    pub fn turn(&self) {
        self.turn_with(|_, _| {});
    }

    /// Observe submitted frames even when the headless desktop has no renderer.
    pub fn turn_with(&self, mut observe: impl FnMut(u64, &Frame)) {
        let now = self.queue.take();
        for (w, what) in now {
            match what {
                What::Event(e) => w.handler.event(e),
                What::Activate => self.activate(&w),
            }
        }
        let now = Instant::now();
        let all = self.windows.borrow().clone();
        for w in all.iter().filter(|w| w.shown.get() && w.frame_at.get().is_some_and(|t| t <= now)) {
            w.frame_at.set(None);
            self.framed.set(true);
            if let Some(frame) = w.handler.frame(now).inspect(|frame| observe(w.id, frame))
                && let Some(renderer) = &self.renderer
                && frame.size.w > 0.
                && frame.size.h > 0.
                && let Err(e) = if self.checks {
                    let drawn = renderer.with(|p| p.check(&mut w.picture.borrow_mut(), &frame, self.scale));
                    drawn.and_then(|r| r.map_err(|e| panic!("{e}")))
                } else {
                    renderer.show(&mut w.picture.borrow_mut(), &frame, self.scale)
                }
            {
                eprintln!("offscreen frame: {e}");
            }
        }
    }

    fn activate(&self, w: &Rc<Headless>) {
        let old = self.active.replace(Some(w.clone()));
        if let Some(old) = old.filter(|o| !Rc::ptr_eq(o, w)) {
            old.handler.event(WindowEvent::ActiveChanged(false));
        }
        w.handler.event(WindowEvent::ActiveChanged(true));
        let pos = Point::new(POINTER.x - w.at.get().x, POINTER.y - w.at.get().y);
        w.handler.input(InputEvent::PointerMove { pos, modifiers: Modifiers::NONE, time_ms: 0 });
    }

    pub fn leave(&self) {
        let all = self.windows.borrow().clone();
        for w in &all {
            w.handler.input(InputEvent::PointerLeave);
        }
    }

    pub fn window(&self, id: u64) -> Option<Rc<Headless>> {
        self.windows.borrow().iter().find(|w| w.id == id).cloned()
    }
}

pub struct Headless {
    id: u64,
    desktop: Weak<Desktop>,
    pub handler: Rc<dyn WindowHandler>,
    pub cursor: Cell<CursorShape>,
    layer: RefCell<Option<LayerSpec>>,
    popup: bool,
    requested: Cell<Size>,
    origin: Cell<Point>,
    /// What came since something asked for the tree.
    pub access: RefCell<Option<Rc<AccessTree>>>,
    size: Cell<Size>,
    at: Cell<Point>,
    shown: Cell<bool>,
    frame_at: Cell<Option<Instant>>,
    picture: RefCell<Option<crate::render::Picture>>,
}

impl std::fmt::Debug for Headless {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Headless({})", self.id)
    }
}

impl Headless {
    fn place(&self) {
        let mut size = self.requested.get();
        let mut origin = self.at.get();
        if let Some(layer) = self.layer.borrow().as_ref()
            && let Some(d) = self.desktop.upgrade()
        {
            let r = layer_geometry(layer, d.screens()[0].geometry, size);
            (origin, size) = (Point::new(r.x, r.y), Size::new(r.w, r.h));
        }
        let moved = self.origin.replace(origin) != origin;
        let resized = self.size.replace(size) != size;
        if self.shown.get() {
            if resized {
                self.later(What::Event(WindowEvent::Resized(size)));
            }
            if moved {
                self.later(What::Event(WindowEvent::Moved(origin)));
            }
        }
    }

    fn later(&self, what: What) {
        if let Some(d) = self.desktop.upgrade()
            && let Some(me) = d.window(self.id)
        {
            d.queue.borrow_mut().push_back((me, what));
        }
    }
}

impl Window for Headless {
    fn id(&self) -> u64 {
        self.id
    }
    fn show(&self) {
        if self.shown.replace(true) {
            return;
        }
        self.later(What::Event(WindowEvent::Resized(self.size.get())));
        self.later(What::Event(WindowEvent::Moved(self.origin.get())));
        self.later(What::Event(WindowEvent::Shown));
        // A popup shares its parent’s activation. Its grab only moves the keyboard.
        if !self.popup {
            self.later(What::Activate);
        }
        self.request_frame();
    }
    fn hide(&self) {
        self.shown.set(false);
    }
    fn close(&self) {
        self.shown.set(false);
        if let Some(d) = self.desktop.upgrade() {
            let gone = d.windows.borrow().iter().position(|w| w.id == self.id);
            let gone = gone.map(|i| d.windows.borrow_mut().remove(i));
            if d.active.borrow().as_ref().is_some_and(|w| w.id == self.id) {
                d.active.take();
            }
            drop(gone);
        }
    }
    fn request_frame(&self) {
        if self.frame_at.get().is_none() {
            self.frame_at.set(Some(Instant::now() + FRAME));
        }
    }
    fn scale(&self) -> f64 {
        self.desktop.upgrade().map_or(1., |d| d.scale)
    }
    fn size(&self) -> Size {
        self.size.get()
    }
    fn set_size(&self, size: Size) {
        self.requested.set(size);
        self.place();
    }
    fn position(&self) -> Option<Point> {
        Some(self.origin.get())
    }
    fn set_position(&self, at: Point) {
        self.at.set(at);
        self.place();
    }
    fn set_cursor(&self, cursor: CursorShape) {
        self.cursor.set(cursor);
    }
    fn activate(&self) {
        self.later(What::Activate);
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn set_limits(&self, _: Size, _: Size) {}
    fn set_title(&self, _: &str) {}
    fn set_state(&self, _: WindowState) {}
    fn start_move(&self) {}
    fn start_resize(&self, _: u32) {}
    fn set_decorations(&self, _: bool) {}
    fn set_input_region(&self, _: Option<Vec<Rect>>) {}
    fn set_opaque_region(&self, _: Option<Vec<Rect>>) {}
    fn set_blur_region(&self, _: Option<Vec<Rect>>) {}
    fn set_layer(&self, layer: &LayerSpec) {
        self.layer.replace(Some(layer.clone()));
        self.place();
    }
    fn reposition_popup(&self, _: PopupAnchor, _: Size) {}
    fn set_popup_grab(&self, _: bool, _: Option<u64>) {}
    fn set_ime(&self, _: Option<ImeState>) {}
    fn set_accessibility(&self, tree: Rc<AccessTree>) {
        self.access.replace(Some(tree));
    }
    fn start_drag(&self, drag: DragSpec) {
        if let Some(d) = self.desktop.upgrade()
            && let Some(me) = d.window(self.id)
        {
            *d.drag.borrow_mut() = Some((Rc::downgrade(&me), drag));
        }
    }
}

// With both edges anchored the compositor supplies that dimension, even
// when the client has only requested a one-pixel placeholder.
pub(crate) fn layer_geometry(layer: &LayerSpec, screen: Rect, requested: Size) -> Rect {
    // Top 1, left 2, right 4, bottom 8.
    let a = layer.anchors;
    let m = layer.margins;
    let axis = |start, end, length: f64, size: f64, before: f64, after: f64| match (a & start != 0, a & end != 0) {
        (true, true) => (before, (length - before - after).max(1.)),
        (true, false) => (before, size),
        (false, true) => (length - after - size, size),
        (false, false) => (((length - size) / 2.).floor(), size),
    };
    let (x, w) = axis(2u32, 4u32, screen.w, requested.w, m.left, m.right);
    let (y, h) = axis(1u32, 8u32, screen.h, requested.h, m.top, m.bottom);
    Rect::new(screen.x + x, screen.y + y, w, h)
}

impl Platform for Desktop {
    fn style_hints(&self) -> StyleHints {
        self.hints.get()
    }
    fn supports_multiple_windows(&self) -> bool {
        true
    }
    fn open(&self, spec: WindowSpec, handler: Rc<dyn WindowHandler>) -> Result<Rc<dyn Window>, String> {
        self.next.set(self.next.get() + 1);
        let w = Rc::new(Headless {
            id: self.next.get(),
            desktop: self.me.clone(),
            handler,
            cursor: Cell::default(),
            popup: matches!(spec.role, WindowRole::Popup { .. }),
            layer: RefCell::new(match spec.role {
                WindowRole::Layer(layer) => Some(layer),
                _ => None,
            }),
            requested: Cell::new(Size::new(spec.size.w.max(1.0), spec.size.h.max(1.0))),
            origin: Cell::new(PLACE),
            size: Cell::default(),
            access: RefCell::default(),
            at: Cell::new(PLACE),
            shown: Cell::default(),
            frame_at: Cell::default(),
            picture: RefCell::default(),
        });
        w.place();
        self.windows.borrow_mut().push(w.clone());
        Ok(w)
    }
    fn screens(&self) -> Vec<Screen> {
        #[cfg(feature = "scroll-replay")]
        let Size { w, h } = self.replay_screen.get();
        #[cfg(not(feature = "scroll-replay"))]
        let (w, h) = (800., 800.);
        let all = Rect::new(0., 0., w, h);
        vec![Screen {
            id: 1,
            name: self.name.clone(),
            manufacturer: String::new(),
            model: String::new(),
            serial: String::new(),
            geometry: all,
            available: all,
            scale: self.scale,
            physical_mm: Size::new(w * 0.254, h * 0.254),
            refresh_hz: 60.0,
            orientation: 0,
        }]
    }
    fn shaders(&self) -> Option<Arc<dyn ShaderMaker>> {
        self.renderer.as_ref().map(|r| r.shaders())
    }
    fn text(&self) -> Rc<dyn TextEngine> {
        self.text.clone()
    }
    fn waker(&self) -> Waker {
        let thread = std::thread::current();
        Arc::new(move || thread.unpark())
    }
    fn dark_mode(&self) -> Option<bool> {
        None
    }
    fn double_click_ms(&self) -> u32 {
        400
    }
    fn open_url(&self, _: &str) -> bool {
        false
    }
    fn beep(&self) {}
    fn set_app_id(&self, _: &str) {}
    fn exit(&self, code: i32) {
        self.exit.set(Some(code))
    }
    fn tray(&self, _: u64, _: Option<TrayIcon>) {}
    fn popup_menu(&self, _: u64, _: Vec<MenuItem>, _: MenuPlace) {}
    fn file_dialog(&self, _: FileDialog, done: Box<dyn FnOnce(Option<Vec<PathBuf>>)>) {
        done(None);
    }
    fn snapshot(&self, frame: &Frame, scale: f64) -> Result<Arc<dyn dux_scene::Snapshot>, String> {
        if let Some(renderer) = &self.renderer
            && self.draw.borrow().is_none()
        {
            return renderer.snapshot(frame, scale);
        }
        Ok(Arc::new(self.render(frame, scale)?))
    }
    /// The cases draw nothing.
    fn render(&self, frame: &Frame, scale: f64) -> Result<Pixels, String> {
        if let Some(draw) = &*self.draw.borrow() {
            return draw(frame, scale);
        }
        if let Some(renderer) = &self.renderer {
            return renderer.render(frame, scale);
        }
        let (width, height) = ((frame.size.w * scale) as u32, (frame.size.h * scale) as u32);
        Ok(Pixels { width, height, rgba: Buffer::zeroed(width as usize * height as usize * 4) })
    }
    fn graphics_api(&self) -> GraphicsApi {
        self.api
    }
    fn graphics_info(&self) -> String {
        self.renderer.as_ref().map(|r| r.info()).unwrap_or_default()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn run(self: Rc<Self>, mut app: Box<dyn App>) -> i32 {
        app.start();
        while self.exit.get().is_none() {
            self.turn();
            if self.clipboard.changed.take() {
                app.event(AppEvent::ClipboardChanged);
            }
            app.collect();
            app.wake();
            // As on the desktop, let the first window draw before spare work.
            if app.has_incubators() && (self.framed.get() || !self.windows.borrow().iter().any(|w| w.shown.get())) {
                let next = self.next_due().into_iter().chain(app.deadline()).min();
                let now = Instant::now();
                app.incubate_until(crate::budget::stop(now, now + FRAME, next));
                continue;
            }
            if self.exit.get().is_some() {
                break;
            }
            if self.clipboard.changed.get() {
                continue;
            }
            // An unpark before park leaves a token, so a worker cannot miss the wait.
            match self.next_due().into_iter().chain(app.deadline()).min() {
                Some(at) if at > Instant::now() => {
                    std::thread::park_timeout(at.saturating_duration_since(Instant::now()))
                }
                Some(_) => (),
                None => std::thread::park(),
            }
        }
        self.exit.take().unwrap()
    }
    fn clipboard(&self, kind: ClipboardKind) -> Rc<dyn Clipboard> {
        match kind {
            ClipboardKind::Selection => self.selection.clone(),
            ClipboardKind::Clipboard => self.clipboard.clone(),
        }
    }
}

#[derive(Default)]
pub(crate) struct Memory {
    items: RefCell<Vec<(String, Vec<u8>)>>,
    /// Since the loop last told of it.
    changed: Cell<bool>,
}

impl Clipboard for Memory {
    fn formats(&self) -> Vec<String> {
        self.items.borrow().iter().map(|(f, _)| f.clone()).collect()
    }

    fn data(&self, mime: &str) -> Option<Vec<u8>> {
        self.items.borrow().iter().find(|(f, _)| f == mime).map(|(_, d)| d.clone())
    }

    fn set(&self, items: Vec<(String, Vec<u8>)>) {
        self.items.replace(items);
        self.changed.set(true);
    }
}

#[test]
fn wakes_from_a_worker_a_deadline_and_the_clipboard() {
    struct Loop(Rc<Desktop>, u8);
    impl App for Loop {
        fn start(&mut self) {}
        fn wake(&mut self) {
            self.1 += 1;
            if self.1 == 1 {
                let wake = self.0.waker();
                std::thread::spawn(move || wake());
            }
            if self.1 == 3 {
                self.0.clipboard(ClipboardKind::Clipboard).set_text("copied")
            }
        }
        fn deadline(&self) -> Option<Instant> {
            (self.1 == 2).then(|| Instant::now() + Duration::from_millis(1))
        }
        fn event(&mut self, event: AppEvent) {
            if event == AppEvent::ClipboardChanged {
                self.0.exit(7)
            }
        }
    }
    let desktop = Desktop::with_renderer(Rc::new(RuneText::new()), 1., GraphicsApi::Software);
    assert_eq!(desktop.clone().run(Box::new(Loop(desktop, 0))), 7);
}

#[test]
fn named_virtual_screen() {
    let text = Rc::new(RuneText::new());
    assert_eq!(
        Desktop::with_screen(text.clone(), 1., GraphicsApi::Software, "HEADLESS-1").screens()[0].name,
        "HEADLESS-1"
    );
    assert!(Desktop::with_renderer(text, 1., GraphicsApi::Software).screens()[0].name.is_empty());
}

#[test]
fn opposing_layer_anchors() {
    // Qt on an 800 x 800 Sway output, with a top bar and a background.
    let mut layer = LayerSpec {
        layer: 2,
        namespace: String::new(),
        anchors: 7,
        margins: dux_scene::Insets { left: 3., right: 7., top: 5., bottom: 0. },
        exclusive_zone: 40,
        keyboard: 0,
    };
    let screen = Rect::new(0., 0., 800., 800.);
    assert_eq!(layer_geometry(&layer, screen, Size::new(1., 40.)), Rect::new(3., 5., 790., 40.));
    layer.anchors = 15;
    layer.margins = Default::default();
    layer.exclusive_zone = -1;
    let r = layer_geometry(&layer, screen, Size::new(100., 100.));
    assert_eq!((r.w, r.h), (800., 800.));
}

#[test]
fn a_layer_stands_at_its_edges() {
    const TOP: u32 = 1;
    const LEFT: u32 = 2;
    const RIGHT: u32 = 4;
    const BOTTOM: u32 = 8;
    let place = |anchors| {
        let margins = dux_scene::Insets { left: 25., top: 20., right: 5., bottom: 10. };
        let namespace = String::new();
        let layer = LayerSpec { layer: 2, namespace, anchors, margins, exclusive_zone: 0, keyboard: 0 };
        layer_geometry(&layer, Rect::new(0., 25., 1000., 700.), Size::new(200., 300.))
    };
    assert_eq!(place(TOP | LEFT), Rect::new(25., 45., 200., 300.));
    assert_eq!(place(BOTTOM | RIGHT), Rect::new(795., 415., 200., 300.));
    assert_eq!(place(TOP | LEFT | RIGHT), Rect::new(25., 45., 970., 300.));
    assert_eq!(place(0), Rect::new(400., 225., 200., 300.));
}

#[test]
fn rendered_desktop_grabs_pixels() {
    let desktop = Desktop::rendered("HEADLESS-1");
    if desktop.renderer.is_none() {
        return;
    }
    let frame = Frame {
        list: Rc::new(dux_scene::DisplayList { cmds: vec![] }),
        size: Size::new(4., 3.),
        clear: dux_scene::Color::BLACK,
    };
    let pixels = desktop.render(&frame, 1.).unwrap();
    assert_eq!((pixels.width, pixels.height), (4, 3));
    assert_eq!(&pixels.rgba[..4], &[0, 0, 0, 255]);
}

#[test]
fn the_first_window_draws_before_background_creation() {
    struct View {
        framed: Cell<bool>,
    }
    impl WindowHandler for View {
        fn frame(&self, _: Instant) -> Option<Frame> {
            self.framed.set(true);
            None
        }
        fn input(&self, _: InputEvent) -> bool {
            false
        }
        fn event(&self, _: WindowEvent) {}
    }
    struct Startup(Rc<Desktop>, Rc<View>);
    impl App for Startup {
        fn start(&mut self) {
            let spec = WindowSpec {
                flags: 1,
                ..WindowSpec::new(WindowRole::Toplevel { parent: None }, Size::new(100., 100.))
            };
            self.0.open(spec, self.1.clone()).unwrap().show();
        }
        fn wake(&mut self) {}
        fn deadline(&self) -> Option<Instant> {
            None
        }
        fn event(&mut self, _: dux_scene::AppEvent) {}
        fn has_incubators(&self) -> bool {
            true
        }
        fn incubate_until(&mut self, _: Instant) {
            assert!(self.1.framed.get());
            self.0.exit(0);
        }
    }
    let desktop = Desktop::with_renderer(Rc::new(RuneText::new()), 1., GraphicsApi::Software);
    let app = Startup(desktop.clone(), Rc::new(View { framed: Cell::new(false) }));
    assert_eq!(desktop.run(Box::new(app)), 0);
}

#[test]
#[cfg(not(feature = "null-gpu"))]
fn a_snapshot_draws_without_reading_pixels_and_survives_device_loss() {
    use dux_scene::{Cmd, Color, DisplayList, ImageCmd, Picture, Snapshot, TextureSource};

    struct Grab(Arc<dyn Snapshot>, Cell<usize>);
    impl std::fmt::Debug for Grab {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("Grab")
        }
    }
    impl Picture for Grab {
        fn size(&self) -> (u32, u32) {
            self.0.size()
        }
        fn pixels(&self) -> Option<Arc<Pixels>> {
            self.1.update(|n| n + 1);
            self.0.clone().pixels()
        }
        fn uploaded(&self) -> bool {
            false
        }
        fn snapshot(&self) -> Option<&dyn Snapshot> {
            Some(&*self.0)
        }
    }

    let desktop = Desktop::rendered("HEADLESS-1");
    let Some(renderer) = &desktop.renderer else { return };
    let mut scene = Frame { list: Rc::default(), size: Size::new(73., 3.), clear: Color::from_u8(193, 22, 43, 255) };
    let immediate = desktop.snapshot(&scene, 1.).unwrap().pixels().unwrap();
    assert_eq!(immediate.rgba.len(), 73 * 3 * 4);
    assert_eq!(&immediate.rgba[..4], &[193, 22, 43, 255]);
    let grab = Rc::new(Grab(desktop.snapshot(&scene, 1.).unwrap(), Cell::default()));
    assert_eq!(grab.0.bytes(), 73 * 3 * 4 + 512 * 3);
    scene.clear = Color::BLACK;
    let rect = Rect::new(0., 0., 73., 3.);
    let cmd = ImageCmd {
        source: TextureSource::Picture(grab.clone()),
        src: rect,
        dst: rect,
        radii: [0.; 4],
        sampling: Default::default(),
        tint: Color::WHITE,
    };
    scene.list = Rc::new(DisplayList { cmds: vec![Cmd::from(cmd)] });
    let check = || {
        let p = desktop.render(&scene, 1.).unwrap();
        assert!(p.rgba.as_chunks::<4>().0.iter().all(|&px| px == [193, 22, 43, 255]));
    };
    check();
    assert_eq!(grab.1.get(), 0);
    let pending = desktop.snapshot(&scene, 1.).unwrap();
    // Its copy in memory is lost with a GPU that hasn't finished it.
    renderer.with(|p| crate::gpu::finish(&p.gpu.device, crate::gpu::PATIENCE)).unwrap().unwrap();
    renderer.lose_gpu();
    check();
    assert_eq!(grab.1.get(), 1);
    assert_eq!(grab.0.bytes(), 2 * 73 * 3 * 4);
    let read = pending.clone().pixels().unwrap();
    assert!(Arc::ptr_eq(&read, &pending.pixels().unwrap()));
    assert_eq!(&read.rgba[..4], &[193, 22, 43, 255]);
}
