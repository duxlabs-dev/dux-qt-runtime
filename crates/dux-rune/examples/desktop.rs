//! What the platform has to offer besides drawing, a button for each. Prints every event. `--mute` hides the buttons
//! from accessibility, so that they need a mouse.

fn main() {
    std::process::exit(run());
}

pub fn run() -> i32 {
    let platform = dux_rune::RunePlatform::new();
    let desk = desk::Desk::new(platform.clone());
    dux_scene::Platform::run(platform, Box::new(desk))
}

mod desk {
    use std::cell::{Cell, RefCell};
    use std::rc::{Rc, Weak};
    use std::time::Instant;

    use dux_rune::RunePlatform;
    use dux_scene::*;

    const BUTTONS: [&str; 18] = [
        "Popup",
        "Plain popup",
        "Menu",
        "Menu at pointer",
        "Open files",
        "Save file",
        "Copy",
        "Show clipboard",
        "Glass window",
        "Holes",
        "Fullscreen",
        "Minimize",
        "Tray",
        "Drag out",
        "Screens",
        "Slider",
        "Text",
        "Quit",
    ];

    pub struct Desk(Rc<View>);

    /// A window of buttons. The popup and the glass window are the same with others.
    struct View {
        me: Weak<View>,
        name: &'static str,
        platform: Rc<RunePlatform>,
        window: RefCell<Option<Rc<dyn Window>>>,
        labels: Vec<&'static str>,
        columns: usize,
        hovered: Cell<Option<usize>>,
        pressed: Cell<Option<(usize, Point)>>,
        opened: RefCell<Vec<Rc<View>>>,
        over: Cell<bool>,
        value: Cell<f64>,
        typed: RefCell<String>,
        full: Cell<bool>,
    }

    impl Desk {
        pub fn new(platform: Rc<RunePlatform>) -> Self {
            Self(View::new("main", platform, BUTTONS.to_vec(), 3))
        }
    }

    impl App for Desk {
        fn start(&mut self) {
            self.0.open(WindowRole::Toplevel { parent: None }, 0, false);
        }

        fn wake(&mut self) {}

        fn deadline(&self) -> Option<Instant> {
            None
        }

        fn event(&mut self, event: AppEvent) {
            println!("app: {event:?} dark {:?}", self.0.platform.dark_mode());
            if event == AppEvent::QuitRequested {
                self.0.platform.exit(0);
            }
        }
    }

    fn pixels(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Rc<Pixels> {
        let rgba = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).flat_map(|(x, y)| f(x, y)).collect();
        Rc::new(Pixels { width: w, height: h, rgba })
    }

    fn action(id: u64, text: &str) -> MenuItem {
        MenuItem::Action {
            id,
            text: text.into(),
            enabled: true,
            checked: None,
            shortcut: String::new(),
            children: Vec::new(),
        }
    }

    fn menu() -> Vec<MenuItem> {
        let mut items = vec![action(1, "&First"), action(2, "Checked"), action(3, "Disabled"), MenuItem::Separator];
        items.push(action(4, "More"));
        if let MenuItem::Action { checked, shortcut, .. } = &mut items[1] {
            (*checked, *shortcut) = (Some(true), "Ctrl+Shift+K".into());
        }
        if let MenuItem::Action { enabled, .. } = &mut items[2] {
            *enabled = false;
        }
        if let MenuItem::Action { children, .. } = &mut items[4] {
            *children = vec![action(5, "Inner")];
        }
        items
    }

    impl View {
        fn new(name: &'static str, platform: Rc<RunePlatform>, labels: Vec<&'static str>, columns: usize) -> Rc<Self> {
            Rc::new_cyclic(|me| Self {
                me: me.clone(),
                name,
                platform,
                window: RefCell::default(),
                labels,
                columns,
                hovered: Cell::default(),
                pressed: Cell::default(),
                opened: RefCell::default(),
                over: Cell::new(false),
                value: Cell::new(0.5),
                typed: RefCell::default(),
                full: Cell::new(false),
            })
        }

        fn size(&self) -> Size {
            Size::new(self.columns as f64 * 140.0 + 20.0, self.labels.len().div_ceil(self.columns) as f64 * 44.0 + 20.0)
        }

        fn place(&self, i: usize) -> Rect {
            let (column, row) = (i % self.columns, i / self.columns);
            Rect::new(15.0 + column as f64 * 140.0, 15.0 + row as f64 * 44.0, 130.0, 34.0)
        }

        fn at(&self, p: Point) -> Option<usize> {
            (0..self.labels.len()).find(|i| self.place(*i).contains(p))
        }

        fn open(&self, role: WindowRole, flags: u32, transparent: bool) {
            let spec = WindowSpec {
                title: format!("dux {}", self.name),
                app_id: "dux-desktop".into(),
                flags,
                transparent,
                ..WindowSpec::new(role, self.size())
            };
            let window = self.platform.open(spec, self.me.upgrade().expect("alive")).expect("a window");
            *self.window.borrow_mut() = Some(window.clone());
            self.tell();
            window.show();
        }

        fn tree(&self) -> AccessTree {
            let of = |i: usize, label: &str| {
                let slider = label == "Slider";
                AccessNode {
                    id: i as u64 + 1,
                    parent: Some(100),
                    role: match label {
                        "Slider" => 0x33,
                        "Text" => 0x2a,
                        _ => 0x2b,
                    },
                    name: label.into(),
                    value: if label == "Text" { self.typed.borrow().clone() } else { String::new() },
                    rect: self.place(i),
                    enabled: true,
                    focusable: true,
                    range: slider.then_some(AccessRange {
                        value: Some(self.value.get()),
                        min: Some(0.0),
                        max: Some(1.0),
                        step: Some(0.1),
                    }),
                    actions: match label {
                        "Slider" => vec![AccessAction::Increase, AccessAction::Decrease],
                        "Text" => vec![AccessAction::Focus, AccessAction::SetValue(String::new())],
                        _ => vec![AccessAction::Press],
                    },
                    ..Default::default()
                }
            };
            let root = AccessNode { id: 100, name: self.name.into(), enabled: true, ..Default::default() };
            let buttons = self.labels.iter().enumerate().map(|(i, l)| of(i, l));
            AccessTree { nodes: std::iter::once(root).chain(buttons).collect(), ..Default::default() }
        }

        fn act(&self, i: usize) {
            println!("{}: {}", self.name, self.labels[i]);
            let Some(window) = self.window.borrow().clone() else { return };
            let p = &self.platform;
            let r = self.place(i);
            match self.labels[i] {
                "Popup" | "Plain popup" | "Next popup" => {
                    let grab = self.labels[i] != "Plain popup";
                    let anchor = PopupAnchor { rect: r, edges: 8 | 2, gravity: 8 | 4, adjustment: 1 | 2 | 8 };
                    let labels = vec!["Next popup", "Text", "Close"];
                    let v = Self::new(if grab { "popup" } else { "plain popup" }, p.clone(), labels, 1);
                    v.open(WindowRole::Popup { parent: window, anchor, grab, press: None }, 0, true);
                    self.opened.borrow_mut().push(v);
                }
                "Menu" => p.popup_menu(1, menu(), MenuPlace::Window { window, at: Point::new(r.x, r.bottom()) }),
                "Menu at pointer" => p.popup_menu(2, menu(), MenuPlace::Pointer),
                "Open files" | "Save file" => {
                    let save = self.labels[i] == "Save file";
                    let spec = FileDialog {
                        title: format!("{} for the demo", self.labels[i]),
                        kind: if save { FileDialogKind::Save } else { FileDialogKind::OpenMany },
                        folder: Some(std::env::temp_dir()),
                        name: "demo.txt".into(),
                        filters: if save { vec![("Text".into(), vec!["*.txt".into()])] } else { Vec::new() },
                        ..Default::default()
                    };
                    p.file_dialog(spec, Box::new(|files| println!("files: {files:?}")));
                }
                "Copy" => {
                    let clip = p.clipboard(ClipboardKind::Selection);
                    clip.set(vec![("text/plain".into(), b"pasted".to_vec()), ("application/x-dux".into(), vec![1, 2])]);
                }
                "Show clipboard" => {
                    for kind in [ClipboardKind::Clipboard, ClipboardKind::Selection] {
                        let clip = p.clipboard(kind);
                        let sizes: Vec<_> =
                            clip.formats().iter().map(|f| clip.data(f).map_or(0, |d| d.len())).collect();
                        println!("clipboard: {:?} {sizes:?}", clip.formats());
                    }
                }
                "Glass window" => {
                    let labels = vec!["Popup", "Holes", "Plain", "Close"];
                    let v = Self::new("glass", p.clone(), labels, 2);
                    v.open(WindowRole::Toplevel { parent: None }, 0x800 | 0x20_0000, true);
                    let size = v.size();
                    if let Some(w) = &*v.window.borrow() {
                        w.set_blur_region(Some(vec![Rect::new(0.0, 0.0, size.w / 2.0, size.h)]));
                    }
                    self.opened.borrow_mut().push(v);
                }
                "Holes" => window.set_input_region(Some((0..self.labels.len()).map(|i| self.place(i)).collect())),
                "Plain" => {
                    window.set_input_region(None);
                    window.set_blur_region(None);
                }
                "Fullscreen" => {
                    let on = !self.full.get();
                    self.full.set(on);
                    window.set_state(if on { WindowState::Fullscreen } else { WindowState::Normal });
                }
                "Minimize" => window.set_state(WindowState::Minimized),
                "Tray" => p.tray(
                    7,
                    Some(TrayIcon {
                        name: "dux-demo".into(),
                        icon: Some(pixels(36, 36, |x, y| {
                            let (dx, dy) = (x as i32 * 2 - 35, y as i32 * 2 - 35);
                            [0, 0, 0, if (500..1200).contains(&(dx * dx + dy * dy)) { 255 } else { 0 }]
                        })),
                        template: true,
                        tooltip: "dux demo".into(),
                        menu: menu(),
                    }),
                ),
                "Screens" => println!("{:#?}", p.screens()),
                "Close" => window.close(),
                "Quit" => p.exit(0),
                _ => {}
            }
        }

        fn drag(&self) {
            if let Some(w) = &*self.window.borrow() {
                println!("{}: dragging out", self.name);
                w.start_drag(DragSpec {
                    data: vec![
                        ("text/plain".into(), b"dragged".to_vec()),
                        ("application/x-dux-tile".into(), vec![4, 2]),
                    ],
                    image: Some(pixels(80, 40, |x, _| [x as u8 * 2, 90, 160, 255])),
                    hot_spot: Point::new(40.0, 20.0),
                    actions: 1 | 2,
                });
            }
        }

        fn changed(&self) {
            if let Some(w) = &*self.window.borrow() {
                w.request_frame();
            }
            self.tell();
        }

        fn tell(&self) {
            if let Some(w) = self.window.borrow().as_ref().filter(|_| !std::env::args().any(|a| a == "--mute")) {
                w.set_accessibility(Rc::new(self.tree()));
            }
        }
    }

    impl WindowHandler for View {
        fn drop_action(&self) -> u32 {
            1
        }
        fn accessibility(&self) -> Option<Rc<AccessTree>> {
            (!std::env::args().any(|a| a == "--mute")).then(|| Rc::new(self.tree()))
        }
        fn frame(&self, _: Instant) -> Option<Frame> {
            let window = self.window.borrow().clone()?;
            let size = window.size();
            let back = if self.over.get() { 0x40 } else { 0x20 };
            let glass = self.name == "glass";
            let clear = Color::from_u8(back, 0x28, 0x34, 255).with_opacity(if glass { 0.3 } else { 1.0 });
            let mut cmds = Vec::new();
            for (i, label) in self.labels.iter().enumerate() {
                let r = self.place(i);
                let lit = self.hovered.get() == Some(i);
                let text = match *label {
                    "Slider" => format!("Slider {:.1}", self.value.get()),
                    "Text" => format!("Text {}", self.typed.borrow()),
                    l => l.into(),
                };
                let font = FontSpec { pixel_size: 13.0, ..Default::default() };
                let layout = self.platform.text().layout(&TextRequest::new(text, font));
                cmds.push(Cmd::from(RectCmd {
                    rect: r,
                    radii: [8.0; 4],
                    fill: Paint::Solid(Color::from_u8(0x50, 0x60, if lit { 0xd0 } else { 0x90 }, 255)),
                    border: 0.0,
                    border_color: Color::TRANSPARENT,
                    antialias: true,
                }));
                cmds.push(Cmd::from(TextCmd {
                    layout,
                    origin: Point::new(r.x + 10.0, r.y + 9.0),
                    color: Color::WHITE,
                    style: TextStyleEffect::Normal,
                    render: TextRender::Qt,
                    selection: None,
                }));
            }
            Some(Frame { list: Rc::new(DisplayList { cmds }), size, clear })
        }

        fn input(&self, event: InputEvent) -> bool {
            if !matches!(event, InputEvent::PointerMove { .. }) {
                println!("{}: {event:?}", self.name);
            }
            match event {
                InputEvent::PointerMove { pos, .. } => {
                    let now = self.at(pos);
                    if self.hovered.replace(now) != now {
                        if let Some(w) = &*self.window.borrow() {
                            w.set_cursor(CursorShape(if now.is_some() { 13 } else { 0 }));
                        }
                        self.changed();
                    }
                    if let Some((i, from)) = self.pressed.get()
                        && self.labels[i] == "Drag out"
                        && (pos.x - from.x).hypot(pos.y - from.y) > 8.0
                    {
                        self.pressed.set(None);
                        self.drag();
                    }
                }
                InputEvent::PointerPress { pos, .. } => self.pressed.set(self.at(pos).map(|i| (i, pos))),
                InputEvent::PointerRelease { pos, .. } => {
                    if let Some((i, _)) = self.pressed.take()
                        && self.at(pos) == Some(i)
                    {
                        self.act(i);
                    }
                }
                InputEvent::PointerLeave => {
                    self.hovered.set(None);
                    self.changed();
                }
                InputEvent::Key(k) if k.pressed => {
                    self.typed.borrow_mut().push_str(&k.text);
                    self.changed();
                }
                InputEvent::Drop(e) => {
                    self.over.set(matches!(e, DropEvent::Enter { .. } | DropEvent::Move { .. }));
                    self.changed();
                }
                _ => {}
            }
            true
        }

        fn event(&self, event: WindowEvent) {
            println!("{}: {event:?}", self.name);
            let window = self.window.borrow().clone();
            match event {
                WindowEvent::CloseRequested => window.iter().for_each(|w| w.close()),
                WindowEvent::Closed => {
                    *self.window.borrow_mut() = None;
                    if self.name == "main" {
                        self.platform.exit(0);
                    }
                }
                WindowEvent::AccessAction { node, action } => match action {
                    AccessAction::Press => self.act(node as usize - 1),
                    AccessAction::Increase => self.value.set((self.value.get() + 0.1).min(1.0)),
                    AccessAction::Decrease => self.value.set((self.value.get() - 0.1).max(0.0)),
                    AccessAction::SetValue(v) => *self.typed.borrow_mut() = v,
                    _ => {}
                },
                _ => {}
            }
            self.changed();
        }
    }
}
