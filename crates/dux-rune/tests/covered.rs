//! A window behind another has its content: as it opens, and after it got another size. On the way into full screen and
//! back it draws only once. It needs the main thread and shows windows on the screen, so it runs only with
//! `DUX_TEST_WINDOWS=1`.

#[path = "common/listed.rs"]
mod listed;
#[cfg(target_os = "macos")]
#[path = "common/spec.rs"]
mod spec;

fn main() {
    if listed::listed("covered") {
        return;
    }
    #[cfg(target_os = "macos")]
    if std::env::var_os("DUX_TEST_WINDOWS").is_some() {
        let code = mac::run();
        println!("windows behind others: {}", if code == 0 { "ok" } else { "FAILED" });
        std::process::exit(code);
    }
    println!("skipped: it shows windows on macOS; run it with DUX_TEST_WINDOWS=1");
}

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use dux_rune::RunePlatform;
    use dux_scene::*;

    use super::spec::plain;

    /// Long enough for the window server to say what is covered.
    const STEP: Duration = Duration::from_millis(500);
    /// For the animation into full screen or back.
    const TURN: Duration = Duration::from_millis(1500);
    const TURNS: usize = 4;
    const STAYS_ON_TOP: u32 = 0x4_0000;
    const SIZES: [Size; 8] = [
        Size::new(300.0, 200.0),
        Size::new(310.0, 210.0),
        Size::new(320.0, 220.0),
        Size::new(330.0, 230.0),
        Size::new(340.0, 240.0),
        Size::new(350.0, 250.0),
        Size::new(360.0, 260.0),
        Size::new(370.0, 270.0),
    ];

    pub fn run() -> i32 {
        let platform = RunePlatform::new();
        let app =
            Test { platform: platform.clone(), cover: None, under: None, step: 0, next: Instant::now(), full: None };
        platform.run(Box::new(app))
    }

    struct Test {
        platform: Rc<RunePlatform>,
        cover: Option<Rc<dyn Window>>,
        under: Option<Rc<dyn Window>>,
        step: usize,
        next: Instant,
        full: Option<Rc<dyn Window>>,
    }

    /// With the frames since the window's state changed.
    #[derive(Default)]
    struct Plain(Cell<u32>);

    impl WindowHandler for Plain {
        fn frame(&self, _: Instant) -> Option<Frame> {
            self.0.set(self.0.get() + 1);
            let clear = Color::from_u8(0x20, 0x28, 0x34, 255);
            Some(Frame { list: Rc::default(), size: Size::new(300.0, 200.0), clear })
        }

        fn input(&self, _: InputEvent) -> bool {
            false
        }

        fn event(&self, e: WindowEvent) {
            match e {
                WindowEvent::StateChanged(_) => self.0.set(0),
                // Once it is in place. It changed size twice by then: without its title bar, and to the one it has.
                WindowEvent::Moved(_) => assert!(self.0.take() <= 1, "it draws for a size on the way"),
                WindowEvent::Shown => self.0.set(0),
                _ => {}
            }
        }
    }

    impl Test {
        fn open(&self, title: &str, size: Size, flags: u32) -> Rc<dyn Window> {
            let spec = WindowSpec { flags, ..plain(title, size) };
            let window = self.platform.open(spec, Rc::new(Plain::default())).expect("a window");
            window.show();
            window
        }

        fn check(&self) {
            let under = self.under.as_ref().expect("a window");
            let (picture, covered) = self.platform.picture(under.id()).expect("a window");
            assert!(covered, "nothing is in front");
            let (size, scale) = (under.size(), under.scale());
            assert_eq!(picture, ((size.w * scale) as u32, (size.h * scale) as u32), "step {}", self.step);
        }
    }

    impl App for Test {
        fn start(&mut self) {
            self.cover = Some(self.open("in front", Size::new(900.0, 700.0), STAYS_ON_TOP));
            self.next = Instant::now() + STEP;
        }

        fn wake(&mut self) {
            if Instant::now() < self.next {
                return;
            }
            match self.step {
                0 => self.under = Some(self.open("behind", SIZES[0], 0)),
                1 => {
                    self.check();
                    // More than there are images for, none of which a covered window gives back by itself.
                    let start = Instant::now();
                    for size in &SIZES[1..] {
                        self.under.iter().for_each(|w| w.set_size(*size));
                    }
                    assert!(start.elapsed() < STEP, "it waits for images: {:?}", start.elapsed());
                }
                2 => {
                    self.check();
                    assert_eq!(self.under.as_ref().map(|w| w.size()), SIZES.last().copied());
                    self.cover.iter().chain(&self.under).for_each(|w| w.close());
                    self.full = Some(self.open("full screen", Size::new(900.0, 700.0), 0));
                }
                step if step < 3 + TURNS => {
                    let state = if step % 2 == 1 { WindowState::Fullscreen } else { WindowState::Normal };
                    self.full.iter().for_each(|w| w.set_state(state));
                }
                _ => self.platform.exit(0),
            }
            self.next = Instant::now() + if self.step < 3 { STEP } else { TURN };
            self.step += 1;
        }

        fn deadline(&self) -> Option<Instant> {
            Some(self.next)
        }

        fn event(&mut self, _: AppEvent) {}
    }
}
