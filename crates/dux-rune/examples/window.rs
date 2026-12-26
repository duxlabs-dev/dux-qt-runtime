//! Opens a window, draws in it and prints every event. `--frames N` closes it after N frames and prints timings.

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let frames = args.iter().position(|a| a == "--frames").and_then(|i| args.get(i + 1)?.parse().ok());
    let platform = dux_rune::RunePlatform::new();
    let app = demo::Demo::new(platform.clone(), frames);
    std::process::exit(dux_scene::Platform::run(platform, Box::new(app)));
}

mod demo {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::time::Instant;

    use dux_rune::RunePlatform;
    use dux_scene::*;

    pub struct Demo {
        platform: Rc<RunePlatform>,
        view: Rc<View>,
    }

    struct View {
        platform: Rc<RunePlatform>,
        window: RefCell<Option<Rc<dyn Window>>>,
        started: Instant,
        frames: Cell<u32>,
        stop: Option<u32>,
        pointer: Cell<Point>,
        typed: RefCell<String>,
        late: RefCell<Vec<f64>>,
        last: Cell<Instant>,
    }

    impl Demo {
        pub fn new(platform: Rc<RunePlatform>, stop: Option<u32>) -> Self {
            let now = Instant::now();
            let view = View {
                platform: platform.clone(),
                window: RefCell::default(),
                started: now,
                frames: Cell::new(0),
                stop,
                pointer: Cell::new(Point::new(200.0, 150.0)),
                typed: RefCell::default(),
                late: RefCell::default(),
                last: Cell::new(now),
            };
            Self { platform, view: Rc::new(view) }
        }
    }

    impl App for Demo {
        fn start(&mut self) {
            println!("loop up after {:.1} ms", self.view.started.elapsed().as_secs_f64() * 1000.0);
            println!(
                "{} after {:.1} ms",
                self.platform.graphics_info(),
                self.view.started.elapsed().as_secs_f64() * 1000.0
            );
            println!("dark {:?}, screens {:#?}", self.platform.dark_mode(), self.platform.screens());
            let spec = WindowSpec {
                title: "dux-rune".into(),
                app_id: "dux-rune".into(),
                min: Size::new(200.0, 150.0),
                // A scripted run doesn't take the keyboard from whoever is at the machine.
                flags: if self.view.stop.is_some() { 0x20_0000 } else { 0 },
                ..WindowSpec::new(WindowRole::Toplevel { parent: None }, Size::new(480.0, 320.0))
            };
            let window = self.platform.open(spec, self.view.clone()).expect("a window");
            window.set_ime(Some(ImeState {
                caret: Rect::new(20.0, 280.0, 1.0, 20.0),
                hints: 0,
                text: String::new(),
                cursor: 0,
                anchor: 0,
                composing: false,
            }));
            window.show();
            *self.view.window.borrow_mut() = Some(window);
        }

        fn wake(&mut self) {}

        fn deadline(&self) -> Option<Instant> {
            None
        }

        fn event(&mut self, event: AppEvent) {
            println!("app: {event:?}");
            if event == AppEvent::QuitRequested {
                self.platform.exit(0);
            }
        }
    }

    fn rect(x: f64, y: f64, w: f64, h: f64, r: f64, color: Color) -> Cmd {
        Cmd::from(RectCmd {
            rect: Rect::new(x, y, w, h),
            radii: [r; 4],
            fill: Paint::Solid(color),
            border: 1.0,
            border_color: Color::from_u8(0x90, 0x90, 0xa0, 255),
            antialias: r > 0.0,
        })
    }

    impl WindowHandler for View {
        fn frame(&self, now: Instant) -> Option<Frame> {
            let n = self.frames.get();
            self.frames.set(n + 1);
            if n > 0 {
                self.late.borrow_mut().push((now - self.last.get()).as_secs_f64() * 1000.0);
            }
            self.last.set(now);
            let window = self.window.borrow().clone()?;
            if let Some(stop) = self.stop {
                if n == stop {
                    let mut gaps = self.late.borrow().clone();
                    let longest = (0..gaps.len()).max_by(|a, b| gaps[*a].total_cmp(&gaps[*b])).unwrap_or(0) + 1;
                    gaps.sort_by(f64::total_cmp);
                    println!(
                        "{n} frames, median {:.2} ms apart, longest {:.2} before frame {longest}, then {:.2}",
                        gaps[gaps.len() / 2],
                        gaps[gaps.len() - 1],
                        gaps[gaps.len().saturating_sub(2)]
                    );
                    window.close();
                    return None;
                }
                window.request_frame();
            }
            let size = window.size();
            let angle = (now - self.started).as_secs_f64() * 90.0;
            let p = self.pointer.get();
            let text = self.platform.text().layout(&TextRequest::new(
                format!("frame {n} {}", self.typed.borrow()),
                FontSpec { pixel_size: 16.0, ..Default::default() },
            ));
            let blue = Color::from_u8(0x80, 0xa0, 0xff, 255);
            let cmds = vec![
                rect(10.0, 10.0, size.w - 20.0, size.h - 20.0, 12.0, Color::from_u8(0x28, 0x28, 0x34, 255)),
                Cmd::Save { transform: Affine::translate(p.x, p.y).then_inner(Affine::rotate(angle)), opacity: 1.0 },
                rect(-40.0, -40.0, 80.0, 80.0, 10.0, blue),
                Cmd::Restore,
                Cmd::from(TextCmd {
                    layout: text,
                    origin: Point::new(20.0, size.h - 40.0),
                    color: Color::WHITE,
                    style: TextStyleEffect::Normal,
                    render: TextRender::Qt,
                    selection: None,
                }),
            ];
            Some(Frame { list: Rc::new(DisplayList { cmds }), size, clear: Color::from_u8(0x18, 0x18, 0x20, 255) })
        }

        fn input(&self, event: InputEvent) -> bool {
            println!("{event:?}");
            match &event {
                InputEvent::PointerMove { pos, .. } => self.pointer.set(*pos),
                InputEvent::Key(k) if k.pressed => self.typed.borrow_mut().push_str(&k.text),
                _ => {}
            }
            if let Some(w) = &*self.window.borrow() {
                w.request_frame();
            }
            true
        }

        fn event(&self, event: WindowEvent) {
            println!("window after {:.1} ms: {event:?}", self.started.elapsed().as_secs_f64() * 1000.0);
            let window = self.window.borrow().clone();
            match event {
                WindowEvent::CloseRequested => window.iter().for_each(|w| w.close()),
                WindowEvent::Closed => self.platform.exit(0),
                _ => window.iter().for_each(|w| w.request_frame()),
            }
        }
    }
}
