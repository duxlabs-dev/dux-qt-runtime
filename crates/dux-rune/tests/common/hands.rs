//! A window of Windows under mouse and keys: what arrives, what shows, and its size and scale.
#![allow(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use dux_rune::RunePlatform;
use dux_scene::*;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput,
};
use windows_sys::Win32::UI::Shell::NIN_SELECT;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GWL_EXSTYLE, GetWindowLongPtrW, GetWindowRect, IDOK, PostMessageW, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOZORDER, SendMessageW, SetCursorPos, SetWindowPos, WM_APP, WM_COMMAND, WM_CONTEXTMENU, WM_DPICHANGED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};

use super::spec::plain;

const TITLE: &str = "dux hands";
const SIZE: Size = Size { w: 300.0, h: 200.0 };

pub fn run() -> i32 {
    let platform = RunePlatform::new();
    let app = Test {
        platform: platform.clone(),
        view: None,
        step: 0,
        since: Instant::now(),
        next: Instant::now(),
        popup: None,
        told: Vec::new(),
        files: Rc::default(),
        link: FileDialogLink::default(),
        frames: 0,
        blind: blind(),
    };
    if app.blind {
        println!("  the screen can't be read here: that frames come is all this sees of colors");
    }
    let code = platform.run(Box::new(app));
    println!("a window under the hands: {}", if code == 0 { "ok" } else { "FAILED" });
    code
}

struct Test {
    platform: Rc<RunePlatform>,
    view: Option<Rc<View>>,
    popup: Option<Rc<View>>,
    told: Vec<AppEvent>,
    /// What each file dialog answered.
    files: Rc<RefCell<Vec<Option<Vec<PathBuf>>>>>,
    link: FileDialogLink,
    step: usize,
    since: Instant,
    next: Instant,
    /// The window's frames before this step.
    frames: u32,
    /// Wine lets nobody read the screen where it draws on Wayland. A frame has to do there.
    blind: bool,
}

#[derive(Default)]
struct View {
    window: RefCell<Option<Rc<dyn Window>>>,
    seen: RefCell<Vec<String>>,
    frames: Cell<u32>,
    color: Cell<u8>,
    /// The `Qt.DropAction` with which it takes what is dragged over it.
    takes: Cell<u32>,
}

impl View {
    fn window(&self) -> Rc<dyn Window> {
        self.window.borrow().clone().expect("a window")
    }

    /// Whether one of them has all of these parts.
    fn saw_like(&self, parts: &[&str]) -> bool {
        self.seen.borrow().iter().any(|s| parts.iter().all(|p| s.contains(p)))
    }

    fn saw(&self, what: &str) -> bool {
        self.seen.borrow().iter().any(|s| s == what)
    }
}

impl WindowHandler for View {
    fn frame(&self, _: Instant) -> Option<Frame> {
        self.frames.set(self.frames.get() + 1);
        let size = self.window.borrow().as_ref()?.size();
        Some(Frame { list: Rc::default(), size, clear: Color::from_u8(self.color.get(), 0x80, 0x20, 255) })
    }

    fn input(&self, e: InputEvent) -> bool {
        self.seen.borrow_mut().push(match e {
            InputEvent::PointerMove { pos, .. } => format!("move {} {}", pos.x, pos.y),
            InputEvent::PointerPress { button, .. } => format!("press {}", button.0),
            InputEvent::PointerRelease { button, .. } => format!("release {}", button.0),
            InputEvent::Wheel { angle, .. } => format!("wheel {} {}", angle.x, angle.y),
            InputEvent::Key(k) if k.pressed => format!("key {:x} {:?}", k.key, k.text),
            other => format!("{other:?}"),
        });
        true
    }

    fn drop_action(&self) -> u32 {
        self.takes.get()
    }

    fn event(&self, e: WindowEvent) {
        self.seen.borrow_mut().push(format!("{e:?}"));
    }
}

type Step = (&'static str, fn(&mut Test), fn(&Test) -> bool);

/// Sway fills no window's screen when it is asked to, and Wine takes that over without a word to the window.
const NOT_BLIND: [&str; 2] = ["it fills the screen", "and comes back"];

/// The class of every menu, and of the window that hears of ours.
const MENU: &str = "#32768";
const HELPER: &str = "dux-rune helper";
/// The title of the file dialogs.
const ASKS: &str = "dux asks";
/// Of the window at the screen's edge.
const EDGE: &str = "dux edge";
/// What is dragged.
const FILE: &str = "file:///C:/a%20b/%C3%BC.txt\r\n";

fn menu() -> Vec<MenuItem> {
    let item = |id, text: &str| MenuItem::Action {
        id,
        text: text.into(),
        enabled: true,
        checked: None,
        shortcut: String::new(),
        children: Vec::new(),
    };
    vec![item(11, "&First"), MenuItem::Separator, item(12, "&Second")]
}

fn tray() -> TrayIcon {
    let icon = Pixels { width: 1, height: 1, rgba: vec![255; 4].into() };
    TrayIcon { name: TITLE.into(), icon: Some(Rc::new(icon)), template: false, tooltip: TITLE.into(), menu: menu() }
}

/// As the system writes it, and without a link in it.
fn folder() -> PathBuf {
    let real = std::env::temp_dir().canonicalize().expect("a folder for what is temporary");
    real.to_string_lossy().trim_start_matches(r"\\?\").into()
}

fn find(class: Option<&str>, title: Option<&str>) -> Option<HWND> {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (class, title) = (class.map(wide), title.map(wide));
    let at = |s: &Option<Vec<u16>>| s.as_ref().map_or(std::ptr::null(), |s| s.as_ptr());
    // SAFETY: both end in a NUL, or aren't there.
    Some(unsafe { FindWindowW(at(&class), at(&title)) }).filter(|w| !w.is_null())
}

fn post(class: &str, message: u32, w: usize, l: isize) {
    let window = find(Some(class), None).expect("the window");
    // SAFETY: a message of plain numbers.
    unsafe { PostMessageW(window, message, w, l) };
}

/// Each begins once what the one before asked for has happened.
const STEPS: &[Step] = &[
    ("it shows its color", |_| {}, |t| t.shows([0x40, 0x80, 0x20])),
    (
        "it is active",
        |t| t.view().window().activate(),
        |t| t.view().saw("ActiveChanged(true)") && t.platform.application_state() == ApplicationState::Active,
    ),
    ("the pointer moves", |t| t.point(40.0, 30.0), |t| t.view().saw("move 40 30")),
    ("a click", |_| mouse(&[(MOUSEEVENTF_LEFTDOWN, 0), (MOUSEEVENTF_LEFTUP, 0)]), |t| t.view().saw("release 1")),
    ("the wheel", |_| mouse(&[(MOUSEEVENTF_WHEEL, -120)]), |t| t.view().saw("wheel 0 -120")),
    ("a letter", |_| key(&[0x41]), |t| t.view().saw("key 41 \"a\"")),
    ("Shift and a letter", |_| key(&[0x10, 0x42]), |t| t.view().saw("key 42 \"B\"")),
    ("Control and a letter", |_| key(&[0x11, 0x43]), |t| t.view().saw("key 43 \"\\u{3}\"")),
    ("an arrow", |_| key(&[0x26]), |t| t.view().saw("key 1000013 \"\"")),
    ("another color", |t| t.recolor(0xc0), |t| t.shows([0xc0, 0x80, 0x20])),
    (
        "QML makes it larger",
        |t| t.view().window().set_size(Size::new(400.0, 250.0)),
        |t| t.view().window().size() == Size::new(400.0, 250.0) && t.shows_at(390.0, 240.0, [0xc0, 0x80, 0x20]),
    ),
    (
        "the user makes it smaller",
        |t| t.resize_by(-100, -50),
        |t| t.view().saw(&format!("{:?}", WindowEvent::Resized(Size::new(300.0, 200.0)))),
    ),
    (
        "it moves",
        |t| t.view().window().set_position(Point::new(150.0, 120.0)),
        |t| t.view().window().position() == Some(Point::new(150.0, 120.0)),
    ),
    ("a popup", Test::open_popup, |t| t.popup().saw("Shown") && t.popup().saw("ActiveChanged(true)")),
    ("which stands by its anchor", |_| {}, |t| t.popup().window().position() == Some(Point::new(160.0, 150.0))),
    ("and gets the keys", |_| key(&[0x58]), |t| t.popup().saw("key 58 \"x\"")),
    (
        "a press beside it closes it",
        |t| {
            t.view().seen.borrow_mut().clear();
            t.point(290.0, 190.0);
            mouse(&[(MOUSEEVENTF_LEFTDOWN, 0), (MOUSEEVENTF_LEFTUP, 0)]);
        },
        |t| t.popup().saw("CloseRequested"),
    ),
    (
        "and does nothing else",
        |t| t.popup().window().close(),
        |t| t.popup().saw("Closed") && !t.view().saw("press 1") && !t.view().saw("release 1"),
    ),
    (
        "the clipboard",
        |t| t.platform.clipboard(ClipboardKind::Clipboard).set_text("ü\n"),
        |t| t.platform.clipboard(ClipboardKind::Clipboard).text() == "ü\n",
    ),
    ("the button is held", |t| t.press(), |t| t.view().saw("press 1")),
    (
        "a drag begins and comes back over the window",
        |t| {
            t.view().takes.set(2);
            t.drag();
        },
        |t| t.view().saw_like(&["Drop(Enter", "text/plain", "text/uri-list", "application/x-dux", "actions: 3"]),
    ),
    ("it moves on", |t| t.point(90.0, 60.0), |t| t.view().saw_like(&["Drop(Move", "x: 90.0, y: 60.0"])),
    ("the window draws meanwhile", |t| t.recolor(0x70), |t| t.view().frames.get() > t.frames),
    (
        "it is dropped",
        |_| mouse(&[(MOUSEEVENTF_LEFTUP, 0)]),
        |t| {
            // What `dragged` gives, by its bytes.
            let (text, file, own) = ("[111, 110, 101, 10, 195, 188]", format!("{:?}", FILE.as_bytes()), "[0, 1, 255]");
            t.view().saw_like(&["Drop(Drop", "action: 2", text, file.trim_matches(['[', ']']), own])
                && t.view().saw("DragFinished(2)")
        },
    ),
    ("the button is held", |t| t.press(), |t| t.view().saw("press 1")),
    (
        "another drag isn't taken",
        |t| {
            t.view().takes.set(0);
            t.drag();
        },
        |t| t.view().saw_like(&["Drop(Enter"]),
    ),
    (
        "and ends with nothing",
        |_| mouse(&[(MOUSEEVENTF_LEFTUP, 0)]),
        |t| t.view().saw("DragFinished(0)") && t.view().saw("Drop(Leave)") && !t.view().saw_like(&["Drop(Drop"]),
    ),
    ("the button is held", |t| t.press(), |t| t.view().saw("press 1")),
    (
        "a third drag",
        |t| {
            t.view().takes.set(1);
            t.drag();
        },
        |t| t.view().saw_like(&["Drop(Enter"]),
    ),
    (
        "is given up with Escape",
        |_| key(&[0x1b]),
        |t| t.view().saw("DragFinished(0)") && !t.view().saw_like(&["Drop(Drop"]),
    ),
    (
        "and clicks arrive as before",
        |t| {
            mouse(&[(MOUSEEVENTF_LEFTUP, 0)]);
            t.view().seen.borrow_mut().clear();
            t.point(50.0, 40.0);
            mouse(&[(MOUSEEVENTF_LEFTDOWN, 0), (MOUSEEVENTF_LEFTUP, 0)]);
        },
        |t| t.view().saw("press 1") && t.view().saw("release 1"),
    ),
    (
        "a menu",
        |t| {
            let at = MenuPlace::Window { window: t.view().window(), at: Point::new(20.0, 20.0) };
            t.platform.popup_menu(7, menu(), at);
        },
        |_| find(Some(MENU), None).is_some(),
    ),
    ("the window draws under it", |t| t.recolor(0x90), |t| t.view().frames.get() > t.frames),
    ("its second item is chosen", |_| key(&[0x28, 0x28, 0x0d]), |t| t.told(AppEvent::Menu { id: 7, item: Some(12) })),
    (
        "a menu where the pointer is",
        |t| t.platform.popup_menu(8, menu(), MenuPlace::Pointer),
        |_| find(Some(MENU), None).is_some(),
    ),
    ("closes with nothing chosen", |_| key(&[0x1b]), |t| t.told(AppEvent::Menu { id: 8, item: None })),
    (
        "an icon in the tray is clicked",
        |t| {
            t.platform.tray(5, Some(tray()));
            post(HELPER, WM_APP + 1, 0, 1 << 16 | NIN_SELECT as isize);
        },
        |t| t.told(AppEvent::Tray { id: 5, event: TrayEvent::Activated }),
    ),
    (
        "its menu opens",
        |_| post(HELPER, WM_APP + 1, 60 << 16 | 50, 1 << 16 | WM_CONTEXTMENU as isize),
        |t| t.told(AppEvent::Tray { id: 5, event: TrayEvent::MenuShown }) && find(Some(MENU), None).is_some(),
    ),
    ("and is closed", |_| key(&[0x1b]), |t| t.told(AppEvent::Tray { id: 5, event: TrayEvent::MenuHidden })),
    (
        "a dialog to save a file",
        |t| {
            t.platform.tray(5, None);
            t.ask(FileDialogKind::Save, "new.txt");
        },
        |_| find(None, Some(ASKS)).is_some(),
    ),
    (
        "gives the file",
        |_| {
            let dialog = find(None, Some(ASKS)).expect("the dialog");
            // SAFETY: a message with plain numbers.
            unsafe { PostMessageW(dialog, WM_COMMAND, IDOK as usize, 0) };
        },
        |t| *t.files.borrow() == [Some(vec![folder().join("new.txt")])],
    ),
    ("a dialog for a folder", |t| t.ask(FileDialogKind::Folder, ""), |_| find(None, Some(ASKS)).is_some()),
    ("is taken away", |t| t.link.close(), |t| t.files.borrow().get(1) == Some(&None)),
    ("a window at the screen's edge", Test::open_at_edge, |t| t.popup().saw("Shown") && t.at_edge(200.0, 80.0)),
    (
        "keeps to it when it grows",
        |t| t.popup().window().set_size(Size::new(240.0, 120.0)),
        |t| t.at_edge(240.0, 120.0),
    ),
    (
        "takes a click but not the keyboard",
        |t| {
            t.view().seen.borrow_mut().clear();
            t.popup().window().set_title(EDGE);
            let at = t.popup().window().position().expect("a place");
            // SAFETY: two plain numbers.
            unsafe { SetCursorPos(at.x as i32 + 20, at.y as i32 + 20) };
            mouse(&[(MOUSEEVENTF_LEFTDOWN, 0), (MOUSEEVENTF_LEFTUP, 0)]);
            key(&[0x59]);
        },
        |t| {
            let window = find(None, Some(EDGE)).expect("the window");
            // SAFETY: it asks for a number.
            let style = unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) } as u32;
            let wanted = WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
            // Wine activates it in spite of its style.
            let kept = t.blind || !t.popup().saw("ActiveChanged(true)") && t.view().saw("key 59 \"y\"");
            t.popup().saw("release 1") && style & wanted == wanted && kept
        },
    ),
    (
        "and closes",
        |t| {
            t.popup().window().close();
            t.view().window().activate();
        },
        |t| t.popup().saw("Closed"),
    ),
    (
        "another scale",
        |t| t.scale(144),
        |t| t.view().window().scale() == 1.5 && t.view().window().size() == Size::new(300.0, 200.0),
    ),
    ("it draws at that scale", |t| t.recolor(0xa0), |t| t.shows_at(290.0, 190.0, [0xa0, 0x80, 0x20])),
    (
        "it fills the screen",
        |t| t.view().window().set_state(WindowState::Maximized),
        |t| t.view().saw("StateChanged(Maximized)"),
    ),
    (
        "and comes back",
        |t| t.view().window().set_state(WindowState::Normal),
        |t| t.view().saw("StateChanged(Normal)") && t.view().window().size() == Size::new(300.0, 200.0),
    ),
    (
        "the GPU is lost",
        |t| {
            t.platform.lose_gpu();
            t.recolor(0x10);
        },
        |t| t.shows([0x10, 0x80, 0x20]),
    ),
];

impl App for Test {
    fn start(&mut self) {
        let view = Rc::new(View { color: Cell::new(0x40), ..Default::default() });
        self.view = Some(self.open(view, WindowRole::Toplevel { parent: None }, SIZE));
    }

    fn wake(&mut self) {
        self.next = Instant::now() + Duration::from_millis(10);
        let Some((name, _, done)) = STEPS.get(self.step) else { return self.platform.exit(0) };
        if self.since.elapsed() < Duration::from_millis(20) {
            return;
        }
        if done(self) {
            println!("  {name}: ok after {} ms", self.since.elapsed().as_millis());
            self.begin(self.step + 1);
        } else if self.since.elapsed() > Duration::from_secs(5) {
            println!("  {name}: FAILED: pixel {:?}, {:?}", self.pixel(), self.view().window());
            println!("  seen: {:?}", self.view().seen.borrow());
            println!("  told: {:?}, files {:?}", self.told, self.files.borrow());
            println!("  popup: {:?}", self.popup.as_ref().map(|p| p.seen.borrow().clone()));
            self.platform.exit(1);
        }
    }

    fn deadline(&self) -> Option<Instant> {
        Some(self.next)
    }

    fn event(&mut self, e: AppEvent) {
        self.told.push(e);
    }
}

impl Test {
    fn view(&self) -> &Rc<View> {
        self.view.as_ref().expect("a window")
    }

    fn popup(&self) -> &Rc<View> {
        self.popup.as_ref().expect("a popup")
    }

    fn open(&self, view: Rc<View>, role: WindowRole, size: Size) -> Rc<View> {
        let spec = WindowSpec { role, ..plain(TITLE, size) };
        let window = self.platform.open(spec, view.clone()).expect("a window");
        *view.window.borrow_mut() = Some(window.clone());
        window.show();
        window.request_frame();
        view
    }

    fn begin(&mut self, mut step: usize) {
        while let Some((name, ..)) = STEPS.get(step).filter(|s| self.blind && NOT_BLIND.contains(&s.0)) {
            println!("  {name}: skipped");
            step += 1;
        }
        self.step = step;
        self.since = Instant::now();
        self.frames = self.view().frames.get();
        if let Some((_, begin, _)) = STEPS.get(step) {
            begin(self);
        }
    }

    fn open_popup(&mut self) {
        let rect = Rect::new(10.0, 10.0, 40.0, 20.0);
        // Below its left corner.
        let anchor = PopupAnchor { rect, edges: 8 | 2, gravity: 8 | 4, adjustment: 1 | 2 };
        let role = WindowRole::Popup { parent: self.view().window(), anchor, grab: true, press: None };
        self.popup = Some(self.open(Rc::default(), role, Size::new(80.0, 60.0)));
    }

    fn open_at_edge(&mut self) {
        let layer = LayerSpec {
            layer: 2,
            namespace: String::new(),
            // Below, at the right.
            anchors: 8 | 4,
            margins: Insets { left: 0.0, top: 0.0, right: 25.0, bottom: 15.0 },
            exclusive_zone: 0,
            keyboard: 2,
        };
        self.popup = Some(self.open(Rc::default(), WindowRole::Layer(layer), Size::new(200.0, 80.0)));
    }

    fn at_edge(&self, w: f64, h: f64) -> bool {
        let (window, free) = (self.popup().window(), self.platform.screens()[0].available);
        let at = Point::new(free.right() - 25.0 - w, free.bottom() - 15.0 - h);
        window.size() == Size::new(w, h) && window.position() == Some(at)
    }

    fn told(&self, what: AppEvent) -> bool {
        self.told.contains(&what)
    }

    fn ask(&mut self, kind: FileDialogKind, name: &str) {
        let (files, link) = (self.files.clone(), FileDialogLink::default());
        self.link = link.clone();
        let filters = vec![("Texts".into(), vec!["*.txt".into()]), (String::new(), vec!["*".into()])];
        let (title, folder, parent) = (ASKS.into(), Some(folder()), Some(self.view().window()));
        let spec = FileDialog { title, kind, folder, name: name.into(), filters, parent, link, ..Default::default() };
        self.platform.file_dialog(spec, Box::new(move |f| files.borrow_mut().push(f)));
    }

    fn recolor(&self, red: u8) {
        self.view().color.set(red);
        self.view().window().request_frame();
    }

    /// Of the desktop, from one of the window.
    fn on_screen(&self, x: f64, y: f64) -> (i32, i32) {
        let w = self.view().window();
        let (at, k) = (w.position().expect("a place"), w.scale());
        // The one monitor there is starts at 0.
        (((at.x + x) * k) as i32, ((at.y + y) * k) as i32)
    }

    fn point(&self, x: f64, y: f64) {
        let (x, y) = self.on_screen(x, y);
        // SAFETY: two plain numbers.
        unsafe { SetCursorPos(x, y) };
    }

    fn press(&self) {
        self.view().seen.borrow_mut().clear();
        self.point(40.0, 30.0);
        mouse(&[(MOUSEEVENTF_LEFTDOWN, 0)]);
    }

    /// Has the window give something to the pointer that may be copied or moved.
    fn drag(&self) {
        let data = [("text/plain", "one\n\u{fc}".as_bytes()), ("text/uri-list", FILE.as_bytes())];
        let mut data: Vec<_> = data.map(|(m, d)| (m.to_owned(), d.to_vec())).into();
        data.push(("application/x-dux".into(), vec![0, 1, 255]));
        let image = Rc::new(Pixels { width: 16, height: 16, rgba: vec![200; 16 * 16 * 4].into() });
        let hot_spot = Point::new(8.0, 8.0);
        self.view().window().start_drag(DragSpec { data, image: Some(image), hot_spot, actions: 3 });
    }

    fn shows(&self, color: [u8; 3]) -> bool {
        self.pixel() == Some(color) || self.drew()
    }

    fn shows_at(&self, x: f64, y: f64, color: [u8; 3]) -> bool {
        self.pixel_at(x, y) == Some(color) || self.drew()
    }

    fn drew(&self) -> bool {
        self.blind && self.view().frames.get() > self.frames
    }

    fn pixel(&self) -> Option<[u8; 3]> {
        let size = self.view().window().size();
        self.pixel_at(size.w / 2.0, size.h / 2.0)
    }

    /// What the screen shows there.
    fn pixel_at(&self, x: f64, y: f64) -> Option<[u8; 3]> {
        let (x, y) = self.on_screen(x, y);
        screen_at(x, y)
    }

    /// The window by its title, and with its frame.
    fn native(&self) -> (HWND, RECT) {
        let w = find(None, Some(TITLE)).expect("the window");
        let mut r = RECT::default();
        // SAFETY: the rectangle is ours.
        unsafe { GetWindowRect(w, &mut r) };
        (w, r)
    }

    fn resize_by(&self, w: i32, h: i32) {
        let (window, r) = self.native();
        let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
        // SAFETY: the window is this process's.
        unsafe { SetWindowPos(window, std::ptr::null_mut(), 0, 0, r.right - r.left + w, r.bottom - r.top + h, flags) };
    }

    /// As if the window came to a monitor of another scale.
    fn scale(&self, dpi: usize) {
        let (window, r) = self.native();
        // SAFETY: the message carries a rectangle, which outlives the call.
        unsafe { SendMessageW(window, WM_DPICHANGED, dpi << 16 | dpi, &raw const r as isize) };
    }
}

fn screen_at(x: i32, y: i32) -> Option<[u8; 3]> {
    // SAFETY: without a window it is the screen's.
    let dc = unsafe { GetDC(std::ptr::null_mut()) };
    // SAFETY: the context is there until it goes back below.
    let c = unsafe { GetPixel(dc, x, y) };
    // SAFETY: it came from there, and nothing uses it any more.
    unsafe { ReleaseDC(std::ptr::null_mut(), dc) };
    (c != u32::MAX).then_some([c as u8, (c >> 8) as u8, (c >> 16) as u8])
}

/// Whether not even the screen's first pixel can be read.
fn blind() -> bool {
    screen_at(0, 0).is_none()
}

fn send(events: &[INPUT]) {
    // SAFETY: the size and the number are those of the list.
    let sent = unsafe { SendInput(events.len() as u32, events.as_ptr(), size_of::<INPUT>() as i32) };
    assert_eq!(sent as usize, events.len(), "Windows takes the input");
}

fn mouse(events: &[(u32, i32)]) {
    let one = |&(flags, turn): &(u32, i32)| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi: MOUSEINPUT { mouseData: turn as u32, dwFlags: flags, ..Default::default() } },
    };
    send(&events.iter().map(one).collect::<Vec<_>>());
}

/// Presses the keys in turn and lets go of them backwards.
fn key(keys: &[u16]) {
    let one = |code: u16, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: code, dwFlags: flags, ..Default::default() } },
    };
    let (down, up) = (keys.iter().map(|k| one(*k, 0)), keys.iter().rev().map(|k| one(*k, KEYEVENTF_KEYUP)));
    send(&down.chain(up).collect::<Vec<_>>());
}
