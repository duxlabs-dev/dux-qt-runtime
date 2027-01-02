//! Windows and popups opened from inside the callbacks of others, and closed the same way.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use dux_rune::application_platform;
use dux_scene::*;

use super::spec::plain;

/// Whether all of them opened and closed, as an exit code.
pub fn run() -> i32 {
    let platform = application_platform(Some("xcb"));
    let app = Test::new(platform.clone());
    platform.run(Box::new(app))
}

/// Each opens the next: the first two from their first frame, the others once shown.
const NAMES: [&str; 5] = ["first", "second", "popup", "nested popup", "without focus"];
const NO_FOCUS: u32 = 0x20_0000;
/// What the first becomes before it is on the screen.
const RESIZED: Size = Size { w: 200.0, h: 120.0 };
const MOVED: Point = Point { x: 300.0, y: 200.0 };

struct Test {
    platform: Rc<dyn Platform>,
    shared: Rc<Shared>,
    until: Instant,
    /// Whether it was dark at each change of the look.
    looks: Vec<Option<bool>>,
}

struct Shared {
    platform: Rc<dyn Platform>,
    open: RefCell<Vec<Rc<View>>>,
    closed: RefCell<Vec<&'static str>>,
}

struct View {
    shared: Rc<Shared>,
    index: usize,
    window: RefCell<Option<Rc<dyn Window>>>,
    followed: Cell<bool>,
    shown: Cell<Vec<Instant>>,
}

impl Test {
    fn new(platform: Rc<dyn Platform>) -> Self {
        let shared = Shared { platform: platform.clone(), open: RefCell::default(), closed: RefCell::default() };
        Self { platform, shared: Rc::new(shared), until: Instant::now() + Duration::from_secs(10), looks: Vec::new() }
    }
}

impl App for Test {
    fn start(&mut self) {
        open(&self.shared, 0);
        let first = self.shared.open.borrow()[0].window.borrow().clone().expect("a window");
        first.set_size(RESIZED);
        first.set_title("renamed");
        first.set_position(MOVED);
        // AppKit isn't up yet: the window that will be there has to know all of it.
        #[cfg(target_os = "macos")]
        assert_eq!((first.size(), first.position()), (RESIZED, None));
    }

    fn wake(&mut self) {
        if self.shared.closed.borrow().len() == NAMES.len() {
            if os::settled(&self.looks) {
                return self.platform.exit(0);
            }
            self.platform.waker()();
        }
        if Instant::now() >= self.until {
            let (open, closed) = (self.shared.open.borrow().len(), self.shared.closed.borrow());
            eprintln!("opened {open}, closed {closed:?}, looks {:?}", self.looks);
            self.platform.exit(1);
        }
    }

    fn deadline(&self) -> Option<Instant> {
        Some(self.until)
    }

    fn event(&mut self, event: AppEvent) {
        if event == AppEvent::ColorSchemeChanged {
            self.looks.push(self.platform.dark_mode());
            os::look(false);
        }
    }
}

fn popup(parent: Rc<dyn Window>) -> WindowRole {
    let rect = Rect::new(10.0, 10.0, 40.0, 20.0);
    let anchor = PopupAnchor { rect, edges: 8 | 2, gravity: 8 | 4, adjustment: 1 | 2 };
    WindowRole::Popup { parent, anchor, grab: true, press: None }
}

fn spec(title: &str, role: WindowRole) -> WindowSpec {
    WindowSpec { role, ..plain(title, Size::new(160.0, 90.0)) }
}

/// Shows two windows and takes them back in the same turn.
fn change_ones_mind(platform: &dyn Platform, parent: Rc<dyn Window>) {
    let open = |title, role| {
        let window = platform.open(spec(title, role), Rc::new(Unseen)).expect("a window");
        window.show();
        window
    };
    open("hidden", WindowRole::Toplevel { parent: None }).hide();
    open("closed popup", popup(parent)).close();
}

struct Unseen;

impl WindowHandler for Unseen {
    fn frame(&self, _: Instant) -> Option<Frame> {
        None
    }

    fn input(&self, _: InputEvent) -> bool {
        false
    }

    fn event(&self, event: WindowEvent) {
        assert_ne!(event, WindowEvent::Shown);
    }
}

fn open(shared: &Rc<Shared>, index: usize) {
    let view = Rc::new(View {
        shared: shared.clone(),
        index,
        window: RefCell::default(),
        followed: Cell::new(false),
        shown: Cell::default(),
    });
    let above = shared.open.borrow().last().and_then(|v| v.window.borrow().clone());
    let role = match above {
        Some(parent) if NAMES[index].contains("popup") => popup(parent),
        _ => WindowRole::Toplevel { parent: None },
    };
    let last = index == NAMES.len() - 1;
    let spec = WindowSpec {
        flags: if last { NO_FOCUS } else { 0 },
        transparent: index == 0 || last,
        decorations: !last,
        ..spec(NAMES[index], role)
    };
    let window = shared.platform.open(spec, view.clone()).expect("a window");
    *view.window.borrow_mut() = Some(window.clone());
    shared.open.borrow_mut().push(view);
    window.show();
    window.request_frame();
}

impl View {
    /// Whether it has been hidden and shown again a few times. A frame is drawn ahead of each show, which must not wait
    /// for the pictures of the show before it.
    fn flickered(&self) -> bool {
        let mut shown = self.shown.take();
        shown.push(Instant::now());
        let (n, took) = (shown.len(), shown[shown.len() - 1] - shown[0]);
        self.shown.set(shown);
        if n <= 10 {
            self.window.borrow().iter().for_each(|w| {
                w.hide();
                w.show();
            });
            return false;
        }
        assert!(took < Duration::from_millis(900), "ten shows took {took:?}");
        true
    }

    /// Opens the next, or closes the last.
    fn follow(&self) {
        if self.followed.replace(true) {
            return;
        }
        if self.index == 0 {
            let first = self.window.borrow().clone().expect("a window");
            // An X11 window manager can move the frame when it maps the window.
            #[cfg(target_os = "linux")]
            assert_eq!(first.size(), RESIZED);
            #[cfg(not(target_os = "linux"))]
            assert_eq!((first.size(), first.position()), (RESIZED, Some(MOVED)));
            os::look(false);
        }
        if self.index == 2 {
            change_ones_mind(&*self.shared.platform, self.window.borrow().clone().expect("a window"));
        }
        if self.index + 1 < NAMES.len() {
            open(&self.shared, self.index + 1);
        } else {
            os::backs();
            os::look(true);
            self.window.borrow().iter().for_each(|w| w.close());
        }
    }
}

impl WindowHandler for View {
    fn frame(&self, _: Instant) -> Option<Frame> {
        if self.index < 2 {
            self.follow();
        }
        let size = self.window.borrow().as_ref()?.size();
        Some(Frame { list: Rc::default(), size, clear: Color::from_u8(0x20, 0x28, 0x34, 255) })
    }

    fn input(&self, _: InputEvent) -> bool {
        false
    }

    fn event(&self, event: WindowEvent) {
        match event {
            WindowEvent::Shown if self.index == NAMES.len() - 1 => {
                if self.flickered() {
                    self.follow();
                }
            }
            WindowEvent::Shown if self.index >= 2 => self.follow(),
            WindowEvent::Closed => {
                self.window.borrow_mut().take();
                self.shared.closed.borrow_mut().push(NAMES[self.index]);
                // Backwards, each from the one that closed before it.
                let before = self.shared.open.borrow().iter().rev().find_map(|v| v.window.borrow().clone());
                if let Some(w) = before {
                    w.close();
                }
            }
            _ => {}
        }
    }
}

#[cfg(target_os = "macos")]
mod os {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSAppearance, NSApplication, NSColor};
    use objc2_foundation::NSString;

    /// Whether the app heard of both looks, and has the menu that comes once its windows are up.
    pub fn settled(looks: &[Option<bool>]) -> bool {
        let app = MainThreadMarker::new().map(NSApplication::sharedApplication);
        app.is_some_and(|a| a.mainMenu().is_some()) && looks.ends_with(&[Some(true), Some(false)])
    }

    /// Makes this app look dark or light, whatever the system does.
    pub fn look(dark: bool) {
        let name = NSString::from_str(if dark { "NSAppearanceNameDarkAqua" } else { "NSAppearanceNameAqua" });
        let app = NSApplication::sharedApplication(MainThreadMarker::new().expect("the main thread"));
        app.setAppearance(NSAppearance::appearanceNamed(&name).as_deref());
    }

    /// A transparent window with a title bar has the window's own colour behind it, one without has none.
    pub fn backs() {
        let app = NSApplication::sharedApplication(MainThreadMarker::new().expect("the main thread"));
        let back = |title: &str| {
            let w = app.windows().iter().find(|w| w.title().to_string() == title).expect("a window");
            (w.isOpaque(), w.backgroundColor())
        };
        assert_eq!(back("renamed"), (false, NSColor::windowBackgroundColor()));
        assert_eq!(back("without focus"), (false, NSColor::clearColor()));
    }
}

/// The look of an app is everybody's there.
#[cfg(any(windows, target_os = "linux"))]
mod os {
    pub fn settled(_: &[Option<bool>]) -> bool {
        true
    }

    pub fn look(_: bool) {}

    pub fn backs() {}
}
