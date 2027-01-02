//! A platform without a screen, and a compositor that notes what it is asked.
#![allow(dead_code)]
use dux_engine::{Engine, Obj};
use dux_scene::*;
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Duration;

pub struct Files(pub String);
impl dux_engine::Source for Files {
    fn unit(&self, url: &str) -> Result<Arc<dux_qml::unit::Unit>, Vec<dux_engine::Error>> {
        Ok(Arc::new(dux_qml::compile(url, &self.0).unwrap()))
    }
}

/// A config that isn't told yet that it is the one in use.
pub fn config(platform: &Rc<Fake>, env: dux_services::env::Env, body: &str) -> Obj {
    with_config(platform, dux_shell::ShellConfig { env, ..Default::default() }, body)
}

pub fn with_config(platform: &Rc<Fake>, options: dux_shell::ShellConfig, body: &str) -> Obj {
    prepared(platform, options, body, |_| {})
}

/// `prepare` is called before the document is made.
pub fn prepared(
    platform: &Rc<Fake>,
    options: dux_shell::ShellConfig,
    body: &str,
    prepare: impl FnOnce(&Engine),
) -> Obj {
    let engine = Engine::new(Files(format!("import QtQuick\nimport Quickshell\n{body}")));
    engine.provide(Rc::new(dux_quick::host::Host::new(platform.clone())));
    let platform = Some(platform.clone() as Rc<dyn Platform>);
    engine.provide(Rc::new(dux_shell::ShellConfig { platform, ..options }));
    dux_quick::register(&engine);
    dux_shell::register(&engine);
    prepare(&engine);
    engine.create("file:///shell.qml").unwrap()
}

pub fn shell(platform: &Rc<Fake>, env: dux_services::env::Env, body: &str) -> Obj {
    let root = config(platform, env, body);
    dux_shell::reload(&root, None);
    root
}

type Turn = Box<dyn FnOnce()>;

pub struct Fake {
    token: Option<String>,
    desk: Option<Rc<Desk>>,
    pub screens: RefCell<Vec<u64>>,
    /// As a compositor without the layer shell.
    pub has_no_layers: Cell<bool>,
    pub windows: RefCell<Vec<Rc<Glass>>>,
    pub text: RefCell<Rc<dyn TextEngine>>,
    pub board: Rc<Board>,
    /// In place of the board.
    pub clipboard: RefCell<Option<Rc<dyn Clipboard>>>,
    pub pictures: RefCell<Option<Rc<dyn ClientBuffers>>>,
    pub keys: RefCell<Option<KeyboardState>>,
    /// The number of the last press in any window.
    pub press: Cell<Option<u64>>,
    later: Rc<RefCell<Vec<Turn>>>,
    #[cfg(unix)]
    pub watched: Watched,
}

impl Fake {
    pub fn new(token: Option<String>, desk: Option<Rc<Desk>>) -> Rc<Self> {
        let screens = RefCell::new(vec![1]);
        Rc::new(Self {
            token,
            desk,
            screens,
            has_no_layers: Cell::default(),
            windows: RefCell::default(),
            text: RefCell::new(Rc::new(NoText)),
            board: Rc::default(),
            clipboard: RefCell::default(),
            pictures: RefCell::default(),
            keys: RefCell::default(),
            press: Cell::default(),
            later: Rc::default(),
            #[cfg(unix)]
            watched: Default::default(),
        })
    }
    /// What the event loop would do now.
    pub fn turn(&self) {
        for f in self.later.take() {
            f()
        }
    }
    pub fn open_windows(&self) -> Vec<Rc<Glass>> {
        self.windows.borrow().iter().filter(|w| !w.closed.get()).cloned().collect()
    }
}

pub struct Glass {
    id: u64,
    pub spec: WindowSpec,
    pub handler: Rc<dyn WindowHandler>,
    pub closed: Cell<bool>,
    /// What it was titled since it opened.
    pub titles: RefCell<Vec<String>>,
    pub framed: Cell<bool>,
    pub keyboard: Cell<u32>,
    pub scale: Cell<f64>,
    pub region: RefCell<Option<Vec<Rect>>>,
    pub layer: RefCell<Option<LayerSpec>>,
    /// `show`, `hide`, and the screens it was sent to.
    pub asked: RefCell<Vec<String>>,
    /// Of a popup, when it last showed.
    pub grab: Cell<(bool, Option<u64>)>,
    later: Weak<RefCell<Vec<Turn>>>,
}
impl std::fmt::Debug for Glass {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "window {}", self.id)
    }
}
impl Glass {
    pub fn tell(&self, event: WindowEvent) {
        self.handler.event(event)
    }
    fn later(&self, event: WindowEvent) {
        let (handler, later) = (self.handler.clone(), self.later.upgrade().unwrap());
        later.borrow_mut().push(Box::new(move || handler.event(event)));
    }
}
impl Window for Glass {
    fn id(&self) -> u64 {
        self.id
    }
    fn show(&self) {
        self.asked.borrow_mut().push("show".into());
        self.later(WindowEvent::Shown)
    }
    fn hide(&self) {
        self.asked.borrow_mut().push("hide".into());
        self.later(WindowEvent::Hidden)
    }
    fn close(&self) {
        self.closed.set(true)
    }
    fn request_frame(&self) {}
    fn scale(&self) -> f64 {
        self.scale.get()
    }
    fn size(&self) -> Size {
        self.spec.size
    }
    fn set_size(&self, _: Size) {}
    fn set_limits(&self, _: Size, _: Size) {}
    fn position(&self) -> Option<Point> {
        None
    }
    fn set_screen(&self, screen: Option<u64>) {
        self.asked.borrow_mut().push(format!("{screen:?}"))
    }
    fn set_title(&self, title: &str) {
        self.titles.borrow_mut().push(title.into())
    }
    fn set_state(&self, _: WindowState) {}
    fn set_cursor(&self, _: CursorShape) {}
    fn activate(&self) {}
    fn start_move(&self) {}
    fn start_resize(&self, _: u32) {}
    fn set_decorations(&self, on: bool) {
        self.framed.set(on)
    }
    fn set_input_region(&self, region: Option<Vec<Rect>>) {
        self.region.replace(region);
    }
    fn set_opaque_region(&self, _: Option<Vec<Rect>>) {}
    fn set_blur_region(&self, _: Option<Vec<Rect>>) {}
    fn set_layer(&self, layer: &LayerSpec) {
        self.keyboard.set(layer.keyboard);
        self.layer.replace(Some(layer.clone()));
    }
    fn reposition_popup(&self, _: PopupAnchor, _: Size) {}
    fn set_popup_grab(&self, grab: bool, press: Option<u64>) {
        self.grab.set((grab, press))
    }
    fn set_ime(&self, _: Option<ImeState>) {}
    fn set_accessibility(&self, _: Rc<AccessTree>) {}
    fn start_drag(&self, _: DragSpec) {}
    fn as_any(&self) -> &dyn Any {
        self
    }
}

impl Platform for Fake {
    fn activation_token(&self, done: Box<dyn FnOnce(Option<String>)>) {
        done(self.token.clone())
    }
    fn desktop(&self) -> Option<Rc<dyn Desktop>> {
        Some(self.desk.clone()?)
    }
    fn text(&self) -> Rc<dyn TextEngine> {
        self.text.borrow().clone()
    }
    fn screens(&self) -> Vec<Screen> {
        let screen = |id: &u64| Screen {
            id: *id,
            name: format!("DP-{id}"),
            manufacturer: String::new(),
            model: String::new(),
            serial: String::new(),
            geometry: Rect { x: 0., y: 0., w: 800., h: 600. },
            available: Rect { x: 0., y: 0., w: 800., h: 600. },
            scale: 1.,
            physical_mm: Size::new(400., 300.),
            refresh_hz: 60.,
            orientation: 2,
        };
        self.screens.borrow().iter().map(screen).collect()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn run(self: Rc<Self>, _: Box<dyn App>) -> i32 {
        panic!()
    }
    fn exit(&self, _: i32) {
        panic!()
    }
    fn waker(&self) -> Waker {
        Arc::new(|| {})
    }
    fn client_buffers(&self) -> Option<Rc<dyn ClientBuffers>> {
        self.pictures.borrow().clone()
    }
    fn keyboard(&self) -> Option<KeyboardState> {
        self.keys.borrow().clone()
    }
    fn last_press(&self) -> Option<u64> {
        self.press.get()
    }
    #[cfg(unix)]
    fn watched(&self) -> Option<&Watched> {
        Some(&self.watched)
    }
    fn open(&self, spec: WindowSpec, handler: Rc<dyn WindowHandler>) -> Result<Rc<dyn Window>, String> {
        if self.has_no_layers.get() && matches!(spec.role, WindowRole::Layer(_)) {
            return Err("no layer shell".into());
        }
        let mut windows = self.windows.borrow_mut();
        let id = windows.len() as u64 + 1;
        let window = Rc::new(Glass {
            id,
            asked: RefCell::default(),
            grab: Cell::default(),
            framed: Cell::new(spec.decorations),
            keyboard: Cell::new(match &spec.role {
                WindowRole::Layer(s) => s.keyboard,
                _ => 0,
            }),
            handler,
            closed: Cell::new(false),
            titles: RefCell::default(),
            spec: spec.clone(),
            scale: Cell::new(1.),
            region: RefCell::default(),
            layer: RefCell::new(match &spec.role {
                WindowRole::Layer(s) => Some(s.clone()),
                _ => None,
            }),
            later: Rc::downgrade(&self.later),
        });
        windows.push(window.clone());
        Ok(window)
    }
    fn clipboard(&self, _: ClipboardKind) -> Rc<dyn Clipboard> {
        self.clipboard.borrow().clone().unwrap_or_else(|| self.board.clone())
    }
    fn dark_mode(&self) -> Option<bool> {
        None
    }
    fn double_click_ms(&self) -> u32 {
        400
    }
    fn open_url(&self, _: &str) -> bool {
        panic!()
    }
    fn beep(&self) {}
    fn set_app_id(&self, _: &str) {}
    fn file_dialog(&self, _: FileDialog, _: Box<dyn FnOnce(Option<Vec<PathBuf>>)>) {
        panic!()
    }
    fn tray(&self, _: u64, _: Option<TrayIcon>) {}
    fn popup_menu(&self, _: u64, _: Vec<MenuItem>, _: MenuPlace) {}
    fn render(&self, _: &Frame, _: f64) -> Result<Pixels, String> {
        panic!()
    }
    fn graphics_info(&self) -> String {
        String::new()
    }
}

#[derive(Default)]
pub struct Board {
    pub text: RefCell<String>,
    /// How often another program had to answer.
    pub asked: Cell<u32>,
}
impl Clipboard for Board {
    fn formats(&self) -> Vec<String> {
        vec!["text/plain".into()]
    }
    fn data(&self, _: &str) -> Option<Vec<u8>> {
        self.asked.set(self.asked.get() + 1);
        Some(self.text.borrow().as_bytes().into())
    }
    fn set(&self, items: Vec<(String, Vec<u8>)>) {
        self.text.replace(String::from_utf8(items[0].1.clone()).unwrap());
    }
}

struct NoText;
impl TextEngine for NoText {
    fn layout(&self, _: &TextRequest) -> Rc<dyn TextLayout> {
        panic!()
    }
    fn metrics(&self, _: &FontSpec) -> FontMetrics {
        panic!()
    }
    fn advance(&self, _: &str, _: &FontSpec) -> f64 {
        0.
    }
    fn tight_bounds(&self, _: &str, _: &FontSpec) -> Rect {
        Rect::default()
    }
    fn outline(&self, _: &str, _: &FontSpec) -> Path {
        panic!()
    }
    fn add_font_file(&self, _: &std::path::Path) -> Result<Vec<String>, String> {
        panic!()
    }
    fn families(&self) -> Vec<String> {
        Vec::new()
    }
    fn resolve_family(&self, _: &FontSpec) -> String {
        String::new()
    }
    fn epoch(&self) -> u64 {
        0
    }
}

/// Notes requests in `log`. What it was given to call stays here for the tests to use.
#[derive(Default)]
pub struct Desk {
    me: Weak<Self>,
    pub log: RefCell<Vec<String>>,
    pub idle: RefCell<Option<Rc<dyn Fn(bool)>>>,
    pub shortcuts: RefCell<Option<Rc<dyn Fn(bool)>>>,
    pub managed: RefCell<Option<Rc<dyn Fn(ToplevelEvent)>>>,
    pub listed: RefCell<Option<Rc<dyn Fn(ToplevelEvent)>>>,
    pub workspaces: RefCell<Option<Rc<dyn Fn(&Workspaces)>>>,
    pub locked: RefCell<Option<Rc<dyn Fn(LockEvent)>>>,
    pub captured: RefCell<Option<Rc<dyn Fn(CaptureEvent)>>>,
    pub grabbed: RefCell<Option<Rc<dyn Fn(bool)>>>,
    pub refuses: Cell<bool>,
}
impl Desk {
    pub fn new() -> Rc<Self> {
        Rc::new_cyclic(|me| Self { me: me.clone(), ..Default::default() })
    }
    pub fn note(&self, what: impl Into<String>) {
        self.log.borrow_mut().push(what.into())
    }
    pub fn told(&self) -> Vec<String> {
        self.log.take()
    }
    fn hold(&self, what: String) -> Option<Hold> {
        self.note(what.clone());
        Some(Box::new(Ends(self.me.upgrade()?, what)))
    }
}
struct Ends(Rc<Desk>, String);
impl Drop for Ends {
    fn drop(&mut self) {
        self.0.note(format!("no {}", self.1))
    }
}
struct Bolt(Rc<Desk>);
impl SessionLock for Bolt {
    fn unlock(&self) {
        self.0.note("unlock")
    }
}
struct Paw(Rc<Desk>);
impl FocusGrab for Paw {
    fn over(&self, windows: &[Rc<dyn Window>]) {
        self.0.note(format!("over {:?}", windows.iter().map(|w| w.id()).collect::<Vec<_>>()))
    }
}
impl Drop for Paw {
    fn drop(&mut self) {
        self.0.note("no grab")
    }
}
struct Lens(Rc<Desk>);
impl Capture for Lens {
    fn texture(&self) -> u64 {
        7
    }
    fn next(&self) {
        self.0.note("next")
    }
}
impl Drop for Lens {
    fn drop(&mut self) {
        self.0.note("no capture")
    }
}
impl Desktop for Desk {
    fn inhibit_idle(&self, window: &dyn Window) -> Option<Hold> {
        self.hold(format!("awake {}", window.id()))
    }
    fn watch_idle(&self, after: Duration, respect: bool, heard: Rc<dyn Fn(bool)>) -> Option<Hold> {
        self.idle.replace(Some(heard));
        self.hold(format!("idle {after:?} {respect}"))
    }
    fn inhibit_shortcuts(&self, window: &dyn Window, heard: Rc<dyn Fn(bool)>) -> Option<Hold> {
        self.shortcuts.replace(Some(heard));
        self.hold(format!("shortcuts {}", window.id()))
    }
    fn grab_focus(&self, heard: Rc<dyn Fn(bool)>) -> Option<Rc<dyn FocusGrab>> {
        self.note("grab");
        self.grabbed.replace(Some(heard));
        Some(Rc::new(Paw(self.me.upgrade()?)))
    }
    fn watch_toplevels(&self, list: ToplevelList, heard: Rc<dyn Fn(ToplevelEvent)>) -> Option<Hold> {
        match list {
            ToplevelList::Managed => self.managed.replace(Some(heard)),
            ToplevelList::Listed => self.listed.replace(Some(heard)),
        };
        Some(Box::new(()))
    }
    fn ask_toplevel(&self, id: u64, what: ToplevelRequest<'_>) {
        self.note(format!("{id} {what:?}"))
    }
    fn can_capture(&self, list: ToplevelList) -> bool {
        list == ToplevelList::Listed
    }
    fn capture(
        &self,
        source: CaptureSource,
        pointer: bool,
        heard: Rc<dyn Fn(CaptureEvent)>,
    ) -> Option<Rc<dyn Capture>> {
        self.note(format!("{source:?} {pointer}"));
        self.captured.replace(Some(heard));
        Some(Rc::new(Lens(self.me.upgrade()?)))
    }
    fn watch_workspaces(&self, heard: Rc<dyn Fn(&Workspaces)>) -> Option<Hold> {
        self.workspaces.replace(Some(heard));
        Some(Box::new(()))
    }
    fn ask_workspace(&self, id: u64, what: WorkspaceRequest) {
        self.note(format!("{id} {what:?}"))
    }
    fn lock(&self, heard: Rc<dyn Fn(LockEvent)>) -> Result<Rc<dyn SessionLock>, String> {
        if self.refuses.get() {
            return Err("not now".into());
        }
        self.note("lock");
        self.locked.replace(Some(heard));
        Ok(Rc::new(Bolt(self.me.upgrade().unwrap())))
    }
}
