//! From an event to the picture, without a window: `cargo run --release -p dux-conformance --example latency -- [CASE...]`.
//!
//! Each scene of `tests/latency` gets one of its steps and then draws a frame, 120 times a second. Printed is the CPU
//! time of that, in µs: the median and the 95th percentile, of the event, of the frame's list of drawing commands, and
//! of the renderer until the GPU has its work, which only draws what changed unless it is told `--whole`. `--long` runs
//! ten times as long, for a profiler. See `tests/latency/README.md`.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use dux_conformance::files;
use dux_engine::{Atom, Engine, Obj, Value};
use dux_quick::host::Host;
use dux_rune::Offscreen;
use dux_rune::headless::Desktop;
use dux_scene::{Button, InputEvent, KeyEvent, Modifiers, Point, ScrollPhase, WindowHandler};

const FRAME: Duration = Duration::from_micros(8333);
const FRAMES: usize = 480;

/// Of the process, so that nothing done on the side is missed.
#[cfg(unix)]
fn cpu() -> Duration {
    let t = rustix::time::clock_gettime(rustix::time::ClockId::ProcessCPUTime);
    Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
}

#[cfg(not(unix))]
fn cpu() -> Duration {
    static START: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(Instant::now);
    START.elapsed()
}

struct Player {
    handler: Rc<dyn WindowHandler>,
    ms: u64,
}

impl Player {
    fn play(&mut self, step: &str) {
        self.ms += 8;
        let words: Vec<&str> = step.split(' ').collect();
        let n = |i: usize| words[i].parse::<f64>().expect("a number");
        let (modifiers, time_ms) = (Modifiers::NONE, self.ms);
        let send = |e| self.handler.input(e);
        match words[0] {
            "move" => send(InputEvent::PointerMove { pos: Point::new(n(1), n(2)), modifiers, time_ms }),
            "press" => {
                send(InputEvent::PointerPress { pos: Point::new(n(1), n(2)), button: Button::LEFT, modifiers, time_ms })
            }
            "release" => send(InputEvent::PointerRelease {
                pos: Point::new(n(1), n(2)),
                button: Button::LEFT,
                modifiers,
                time_ms,
            }),
            "wheel" => send(InputEvent::Wheel {
                pos: Point::new(n(1), n(2)),
                angle: Point::new(n(3), n(4)),
                pixels: None,
                inverted: false,
                phase: ScrollPhase::None,
                modifiers,
                time_ms,
            }),
            "key" => [true, false].into_iter().all(|pressed| send(InputEvent::Key(key(words[1], pressed, time_ms)))),
            _ => panic!("no step {step}"),
        };
    }
}

fn key(name: &str, pressed: bool, time_ms: u64) -> KeyEvent {
    let (key, text) = match name {
        "Backspace" => (0x0100_0003, "\u{8}".to_owned()),
        letter => (letter.to_uppercase().chars().next().expect("a letter") as u32, letter.to_owned()),
    };
    KeyEvent { key, text, pressed, time_ms, modifiers: Modifiers::NONE, repeat: false, scan_code: 0, plain: 0 }
}

fn steps(window: &Obj, name: &str) -> Vec<String> {
    let Some(slot) = window.ty().slot(Atom::new(name)) else { return Vec::new() };
    let Value::Js(all) = window.get(slot) else { panic!("{name} is a list") };
    let step = |v: &Value| v.as_str().expect("a step").to_string();
    window.engine().js().entries(&all).iter().map(|(_, v)| step(v)).collect()
}

fn run(path: &Path, long: bool, whole: bool) {
    let engine = Engine::new(files::Files(None));
    let renderer = Offscreen::default();
    let desktop = Desktop::with_renderer(renderer.text(), 1.0, renderer.graphics_api());
    engine.provide(Rc::new(Host::new(desktop.clone())));
    dux_quick::register(&engine);
    dux_controls::register(&engine);
    engine.on_warning(|e| eprintln!("{e}"));
    let window = engine.create(&files::url_of(path)).unwrap_or_else(|e| panic!("{e:?}"));
    for _ in 0..5 {
        engine.poll();
        desktop.turn();
        std::thread::sleep(FRAME);
    }
    let handler = desktop.window(1).expect("a window").handler.clone();
    let mut player = Player { handler: handler.clone(), ms: 1000 };
    steps(&window, "before").iter().for_each(|s| player.play(s));
    let steps = steps(&window, "steps");
    let frames = if long { FRAMES * 10 } else { FRAMES };
    let mut costs: [Vec<Duration>; 4] = Default::default();
    let mut picture = None;
    let mut next = Instant::now();
    for i in 0..frames {
        let start = cpu();
        player.play(&steps[i % steps.len()]);
        engine.poll();
        let handled = cpu();
        let frame = handler.frame(Instant::now());
        let listed = cpu();
        if let Some(frame) = &frame {
            let drawn =
                if whole { renderer.measure(frame, 1.0).map(|_| ()) } else { renderer.show(&mut picture, frame, 1.0) };
            drawn.expect("it can be drawn");
        }
        let drawn = cpu();
        for (all, took) in costs.iter_mut().zip([handled - start, listed - handled, drawn - listed, drawn - start]) {
            all.push(took);
        }
        next += FRAME;
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let [event, list, render, all] = costs.map(|mut all| {
        all.drain(..frames / 8);
        all.sort();
        let at = |p: usize| all[all.len() * p / 100].as_secs_f64() * 1e6;
        format!("{:7.1} ({:.1})", at(50), at(95))
    });
    println!("{name:<8} all {all}   event {event}   frame {list}   render {render}");
    window.destroy();
    engine.shut_down();
}

fn main() {
    let scenes = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/latency");
    let args: Vec<String> = std::env::args().skip(1).collect();
    let whole = args.iter().any(|a| a == "--whole");
    let long = args.iter().any(|a| a == "--long");
    let picked: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    for name in ["hover", "press", "key", "wheel", "drag"] {
        if picked.is_empty() || picked.iter().any(|p| *p == name) {
            run(&scenes.join(format!("{name}.qml")), long, whole);
        }
    }
}
