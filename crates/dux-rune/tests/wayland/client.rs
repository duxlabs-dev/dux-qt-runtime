//! The program a case runs: windows that log what they hear, and steps that wait for something each.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use dux_rune::RunePlatform;
use dux_scene::*;

use super::server::{Options, Shared};

#[derive(Default)]
pub struct View {
    pub window: RefCell<Option<Rc<dyn Window>>>,
    pub events: RefCell<Vec<WindowEvent>>,
    pub inputs: RefCell<Vec<InputEvent>>,
    /// Whether it had become active when the last press came.
    pub pressed_active: Cell<Option<bool>>,
    pub on_press: RefCell<Option<Box<dyn FnOnce(&dyn Window)>>>,
    /// Runs while each key is handled.
    pub on_key: RefCell<Option<Box<dyn Fn()>>>,
    pub frames: Cell<u32>,
    pub input_only: Cell<bool>,
    pub transparent: Cell<bool>,
    pub list: RefCell<Rc<DisplayList>>,
    pub cursor_on_move: Cell<Option<CursorShape>>,
    pub times: RefCell<Vec<Instant>>,
    /// Always has another frame.
    pub busy: Cell<bool>,
    /// And it looks the same.
    pub same: Cell<bool>,
    /// Runs as part of each frame.
    pub each: RefCell<Option<Box<dyn Fn(&dyn Window)>>>,
    pub tree: RefCell<Option<Rc<AccessTree>>>,
}

impl View {
    pub fn window(&self) -> Rc<dyn Window> {
        self.window.borrow().clone().expect("an open window")
    }

    pub fn heard(&self, e: &WindowEvent) -> bool {
        self.events.borrow().contains(e)
    }

    pub fn pressed(&self) -> bool {
        self.inputs.borrow().iter().any(|e| matches!(e, InputEvent::PointerPress { .. }))
    }

    pub fn released(&self) -> bool {
        self.inputs.borrow().iter().any(|e| matches!(e, InputEvent::PointerRelease { .. }))
    }
}

impl WindowHandler for View {
    fn can_prepare_frame(&self) -> bool {
        self.input_only.get() || self.transparent.get()
    }

    fn frame(&self, now: Instant) -> Option<Frame> {
        if self.input_only.get() {
            return None;
        }
        self.frames.set(self.frames.get() + 1);
        self.times.borrow_mut().push(now);
        let window = self.window.borrow().clone()?;
        if self.busy.get() {
            window.request_frame();
        }
        if let Some(each) = &*self.each.borrow() {
            each(&*window);
        }
        // Of another colour each time, where there is always another: one that looks the same isn't shown.
        let red = if self.busy.get() && !self.same.get() { self.frames.get() as u8 } else { 40 };
        let clear = if self.transparent.get() { Color::TRANSPARENT } else { Color::from_u8(red, 80, 160, 255) };
        let mut list = self.list.borrow().clone();
        if self.transparent.get() {
            let shadow = ShadowCmd {
                rect: Rect::new(1.0, 1.0, 20.0, 20.0),
                radii: [0.0; 4],
                color: Color::BLACK,
                offset: Point::default(),
                blur: 4.0,
                spread: 0.0,
            };
            Rc::make_mut(&mut list).cmds.push(Cmd::Child {
                transform: Affine::IDENTITY,
                opacity: 0.0,
                list: Rc::new(DisplayList { cmds: vec![shadow.into()] }),
            });
        }
        Some(Frame { list, size: window.size(), clear })
    }

    fn input(&self, event: InputEvent) -> bool {
        if matches!(event, InputEvent::PointerMove { .. })
            && let Some(shape) = self.cursor_on_move.take()
        {
            self.window().set_cursor(shape);
        }
        if matches!(event, InputEvent::PointerPress { .. } | InputEvent::Key(KeyEvent { pressed: true, .. })) {
            self.pressed_active.set(Some(self.heard(&WindowEvent::ActiveChanged(true))));
        }
        if matches!(event, InputEvent::Key(KeyEvent { pressed: true, .. }))
            && let Some(press) = self.on_press.take()
        {
            press(&*self.window());
        }
        if matches!(event, InputEvent::Key(_))
            && let Some(key) = &*self.on_key.borrow()
        {
            key();
        }
        self.inputs.borrow_mut().push(event);
        true
    }

    fn event(&self, event: WindowEvent) {
        self.events.borrow_mut().push(event);
    }

    fn accessibility(&self) -> Option<Rc<AccessTree>> {
        self.tree.borrow().clone()
    }
}

pub struct Test {
    pub platform: Rc<RunePlatform>,
    pub server: Shared,
    pub incubation: Rc<Cell<u32>>,
    pub apps: RefCell<Vec<AppEvent>>,
    /// Another program asks for something.
    pub asked: Rc<Cell<bool>>,
    /// The app says that it isn't done with what it was asked for.
    pub unsettled: Cell<bool>,
    pub wakes: Cell<u32>,
}

impl Test {
    pub fn spec(title: &str) -> WindowSpec {
        WindowSpec {
            title: title.into(),
            app_id: "dux.test".into(),
            flags: 1,
            ..WindowSpec::new(WindowRole::Toplevel { parent: None }, Size::new(300.0, 200.0))
        }
    }

    pub fn open(&self, spec: WindowSpec) -> Rc<View> {
        let view = self.hidden(spec);
        view.window().show();
        view
    }

    pub fn hidden(&self, spec: WindowSpec) -> Rc<View> {
        let view = Rc::new(View::default());
        let window = self.platform.open(spec, view.clone()).expect("a window");
        *view.window.borrow_mut() = Some(window);
        view
    }
}

/// A name, and what runs with the socket's.
pub type Case = (&'static str, fn(&str));

/// Runs again until it says it is done.
pub type Step = (&'static str, Box<dyn FnMut(&Test) -> bool>);

struct Run {
    test: Rc<Test>,
    steps: std::vec::IntoIter<Step>,
    now: Option<Step>,
    until: Instant,
    again: Instant,
}

/// Long, as other tests can keep the GPU busy for seconds.
const PATIENCE: Duration = Duration::from_secs(30);
/// What is worth a word.
const SLOW: Duration = Duration::from_secs(3);

pub fn run(name: &str, options: Options, steps: Vec<Step>) {
    assert_eq!(run_to_end(name, options, steps).0, 0, "the loop's exit code");
}

/// With the exit code, for cases that end otherwise.
pub fn run_to_end(name: &str, options: Options, steps: Vec<Step>) -> (i32, Rc<Test>) {
    let server = Shared::start(name, options);
    let platform = RunePlatform::new();
    let test = Rc::new(Test {
        platform: platform.clone(),
        server,
        incubation: Rc::default(),
        apps: RefCell::default(),
        asked: Rc::default(),
        unsettled: Cell::default(),
        wakes: Cell::default(),
    });
    let mut steps = steps.into_iter();
    let now = steps.next();
    let again = Instant::now();
    let code = platform.run(Box::new(Run { test: test.clone(), steps, now, until: again + PATIENCE, again }));
    let errors = test.server.get().errors.clone();
    assert!(errors.is_empty(), "the client broke the protocol: {errors:?}");
    (code, test)
}

impl App for Run {
    fn start(&mut self) {}

    fn collect(&mut self) -> bool {
        self.test.asked.take()
    }

    fn settled(&self) -> bool {
        !self.test.unsettled.get()
    }

    fn wake(&mut self) {
        self.test.wakes.update(|n| n + 1);
        self.again = Instant::now() + Duration::from_millis(2);
        while let Some((what, step)) = &mut self.now {
            if !step(&self.test) {
                assert!(Instant::now() < self.until, "waited too long: {what}");
                return;
            }
            let took = (Instant::now() + PATIENCE).saturating_duration_since(self.until);
            if took > SLOW {
                eprintln!("{what}: after {took:.1?}");
            }
            self.now = self.steps.next();
            self.until = Instant::now() + PATIENCE;
        }
        self.test.platform.exit(0);
    }

    fn has_incubators(&self) -> bool {
        self.test.incubation.get() > 0
    }

    fn incubate_until(&mut self, _: Instant) {
        self.test.incubation.update(|n| n - 1);
    }

    fn deadline(&self) -> Option<Instant> {
        Some(self.again)
    }

    fn event(&mut self, event: AppEvent) {
        self.test.apps.borrow_mut().push(event);
    }
}
