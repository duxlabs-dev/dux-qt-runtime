//! Our half of tests/perf/text/run.py: `text_cost Cost.qml CASE,CASE ROUNDS`. Counts are those of its probe, if there.
use std::fs::File;
use std::io::{Read, Seek};
use std::rc::Rc;
use std::time::Instant;

use dux_conformance::{desktop::Desktop, files};
use dux_engine::{Engine, Obj, Value};
use dux_quick::{host::Host, item, window};
use dux_rune::Offscreen;
use dux_scene::Size;

/// The UI thread's nanoseconds on a CPU, its allocations and their bytes, and the bytes all threads hold.
fn cost(counts: Option<&File>) -> [i64; 4] {
    // It counts up to the last tick or change of tasks.
    std::thread::yield_now();
    let ran = std::fs::read_to_string("/proc/thread-self/schedstat").unwrap_or_default();
    let ran = ran.split(' ').next().and_then(|n| n.parse().ok()).unwrap_or(0);
    let mut b = [0; 24];
    if let Some(mut f) = counts {
        f.rewind().and_then(|()| f.read_exact(&mut b)).expect("counters");
    }
    let [a, bytes, held] = [0, 8, 16].map(|i| i64::from_le_bytes(b[i..i + 8].try_into().expect("eight")));
    [ran, a, bytes, held]
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [path, cases, rounds] = args.as_slice() else { return Err("text_cost FILE.qml CASES ROUNDS".into()) };
    let rounds: usize = rounds.parse().map_err(|_| "rounds")?;
    let counts = std::env::var_os("PROBE_COUNTERS").map(|p| File::open(p).expect("the probe's counters"));
    let cost = || cost(counts.as_ref());

    // More of them for a profile.
    let steps = std::env::var("STEPS").ok().and_then(|n| n.parse().ok()).unwrap_or(100);

    let draw = Offscreen::default();
    let platform = Desktop::with_renderer(draw.text(), 1.0, draw.graphics_api());
    let engine = Engine::new(files::Files(None));
    engine.provide(Rc::new(Host::new(platform.clone())));
    dux_quick::register(&engine);
    engine.on_warning(|w| eprintln!("{w}"));
    let root = engine.create(&files::url_of(std::path::Path::new(path))).map_err(|e| format!("{e:?}"))?;
    let view = Obj::of(&engine, &window::WINDOW);
    let scene = window::scene_of(&view).ok_or("no scene")?;
    let size = item::geometry(&root);
    view.set(window::window::WIDTH, size.w);
    view.set(window::window::HEIGHT, size.h);
    scene.set_size(Size::new(size.w, size.h));
    item::set_parent_item(&root, Some(scene.content()));

    let turn = || {
        for _ in 0..3 {
            engine.poll();
            platform.turn();
        }
    };
    // Up to the display list, for what texts hold by themselves.
    let undrawn = std::env::var_os("UNDRAWN").is_some();
    let ours = std::cell::Cell::new(0.0);
    let picture = std::cell::RefCell::new(None);
    let frame = || {
        engine.poll();
        platform.turn();
        scene.advance(Instant::now());
        let list = scene.draw();
        if undrawn {
            return;
        }
        // As a window does: what stays as it was isn't drawn again.
        let start = Instant::now();
        draw.show(&mut picture.borrow_mut(), &list, 1.0).expect("a frame");
        ours.set(ours.get() + start.elapsed().as_secs_f64() * 1e3);
    };
    let call = |name: &str, args: &[Value]| {
        if let Err(e) = engine.invoke(&root, name, args).expect(name) {
            panic!("{name}: {e:?}");
        }
    };
    let tell = |case: &str, what: &str, a: [i64; 4], n: f64| {
        let b = cost();
        let [ran, count, bytes, held] = [0, 1, 2, 3].map(|i| (b[i] - a[i]) as f64);
        println!(
            r#"{{"case": "{case}", "what": "{what}", "ms": {}, "allocs": {}, "kb": {}, "live_kb": {}, "renderer_ms": {}}}"#,
            ran / 1e6 / n,
            count / n,
            bytes / 1024.0 / n,
            held / 1024.0,
            ours.replace(0.0) / n
        );
    };
    for _ in 0..5 {
        frame();
    }
    for case in cases.split(',') {
        for round in 0..if case == "typing" { 1 } else { rounds } {
            call("prepare", &[case.into(), round.into()]);
            turn();
            frame();
            ours.set(0.0);
            let before = cost();
            call("make", &[]);
            frame();
            tell(case, "make", before, 1.0);
            turn();
            frame();
            // As the next change comes in a window at rest.
            std::thread::sleep(std::time::Duration::from_millis(150));
            frame();
            tell(case, "rest", before, 1.0);
            if case != "items" {
                for i in 0..20usize {
                    call("step", &[i.into()]);
                    frame();
                }
                ours.set(0.0);
                let before = cost();
                for i in 20..20 + steps {
                    call("step", &[i.into()]);
                    frame();
                }
                tell(case, "step", before, steps as f64);
            }
            call("clear", &[]);
            turn();
            for _ in 0..3 {
                frame();
            }
            tell(case, "left", before, 1.0);
        }
    }
    tell("all", "end", [0; 4], 1.0);
    root.destroy();
    view.destroy();
    engine.shut_down();
    Ok(())
}
