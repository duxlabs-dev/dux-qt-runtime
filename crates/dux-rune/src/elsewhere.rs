//! Systems without windows yet: it draws offscreen and sets text, and says what it can't do.

use std::any::Any;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use dux_scene::{
    App, Clipboard, ClipboardKind, FileDialog, Frame, MenuItem, MenuPlace, Pixels, Platform, Screen, ShaderMaker,
    TextEngine, TrayIcon, Waker, Window, WindowHandler, WindowSpec,
};

use crate::offscreen::Offscreen;
use crate::render::ExternalFrame;

#[derive(Default)]
pub struct RunePlatform {
    draw: Offscreen,
    clipboards: [Rc<crate::headless::Memory>; 2],
    /// Said once each.
    said: RefCell<BTreeSet<&'static str>>,
}

impl RunePlatform {
    pub fn new() -> Rc<Self> {
        Rc::default()
    }

    /// Sets, replaces or removes what `TextureSource::External(id)` draws.
    pub fn set_external(&self, id: u64, frame: Option<ExternalFrame>) -> Result<(), String> {
        self.draw.set_external(id, frame)
    }

    fn missing(&self, what: &'static str) {
        if self.said.borrow_mut().insert(what) {
            eprintln!("dux-rune: {what} not there yet on {}", std::env::consts::OS);
        }
    }
}

impl Platform for RunePlatform {
    fn run(self: Rc<Self>, _: Box<dyn App>) -> i32 {
        self.missing("windows are");
        1
    }

    fn exit(&self, _: i32) {}

    fn waker(&self) -> Waker {
        Arc::new(|| {})
    }

    fn shaders(&self) -> Option<Arc<dyn ShaderMaker>> {
        Some(self.draw.shaders())
    }

    fn text(&self) -> Rc<dyn TextEngine> {
        self.draw.text()
    }

    fn screens(&self) -> Vec<Screen> {
        self.missing("screens are");
        Vec::new()
    }

    fn open(&self, _: WindowSpec, _: Rc<dyn WindowHandler>) -> Result<Rc<dyn Window>, String> {
        Err(format!("windows are not there yet on {}", std::env::consts::OS))
    }

    fn clipboard(&self, kind: ClipboardKind) -> Rc<dyn Clipboard> {
        self.missing("the system's clipboard is");
        self.clipboards[usize::from(kind == ClipboardKind::Selection)].clone()
    }

    fn dark_mode(&self) -> Option<bool> {
        None
    }

    fn double_click_ms(&self) -> u32 {
        400
    }

    fn open_url(&self, _: &str) -> bool {
        self.missing("opening links is");
        false
    }

    fn beep(&self) {
        self.missing("the bell is");
    }

    fn set_app_id(&self, _: &str) {}

    fn file_dialog(&self, _: FileDialog, _: Box<dyn FnOnce(Option<Vec<PathBuf>>)>) {
        self.missing("file dialogs are");
    }

    fn tray(&self, _: u64, _: Option<TrayIcon>) {
        self.missing("tray icons are");
    }

    fn popup_menu(&self, _: u64, _: Vec<MenuItem>, _: MenuPlace) {
        self.missing("native menus are");
    }

    fn render(&self, frame: &Frame, scale: f64) -> Result<Pixels, String> {
        self.draw.render(frame, scale)
    }

    fn graphics_api(&self) -> dux_scene::GraphicsApi {
        self.draw.graphics_api()
    }

    fn graphics_info(&self) -> String {
        self.draw.info()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
