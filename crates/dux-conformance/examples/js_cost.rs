//! Our half of tests/perf/js/run.py: `js_cost Cases.qml CASE`. `ROUNDS` in the environment makes it run longer than its
//! twelve, for a profile.
use std::rc::Rc;

use dux_conformance::{desktop::Desktop, files};
use dux_engine::{Engine, Value};
use dux_quick::host::Host;
use dux_rune::Offscreen;

/// The thread's microseconds on a CPU.
#[cfg(unix)]
fn ran() -> f64 {
    use rustix::time::{ClockId, clock_gettime};
    let t = clock_gettime(ClockId::ThreadCPUTime);
    t.tv_sec as f64 * 1e6 + t.tv_nsec as f64 / 1e3
}
/// The time that went by, as std knows no other.
#[cfg(not(unix))]
fn ran() -> f64 {
    static START: std::sync::LazyLock<std::time::Instant> = std::sync::LazyLock::new(std::time::Instant::now);
    START.elapsed().as_secs_f64() * 1e6
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [path, case] = args.as_slice() else { return Err("js_cost FILE.qml CASE".into()) };
    let draw = Offscreen::default();
    let engine = Engine::new(files::Files(None));
    engine.provide(Rc::new(Host::new(Desktop::with_renderer(draw.text(), 1.0, dux_scene::GraphicsApi::Null))));
    dux_quick::register(&engine);
    engine.on_warning(|w| eprintln!("{w}"));
    let path = std::path::absolute(path).map_err(|e| e.to_string())?;
    let root = engine.create(&files::url_of(&path)).map_err(|e| format!("{e:?}"))?;
    let call = |name: &str, args: &[Value]| {
        engine.invoke(&root, name, args).ok_or(format!("no {name}"))?.map_err(|e| format!("{name}: {e:?}"))
    };
    let run = |n: u32| {
        let start = ran();
        let got = call("run", &[Value::String(case.as_str().into()), Value::Number(n.into())]);
        engine.poll();
        (ran() - start, got)
    };
    call("prepare", &[])?;
    if case == "nothing" {
        return Ok(());
    }
    let result = run(60).1?.text();
    let mut n = 60;
    loop {
        let (took, _) = run(n);
        if took >= 20e3 {
            break;
        }
        n *= 2;
    }
    let least =
        (0..std::env::var("ROUNDS").map_or(12, |n| n.parse().unwrap_or(12))).map(|_| run(n).0).fold(f64::MAX, f64::min)
            / f64::from(n);
    println!(r#"{{"result": "{result}", "us": {least}}}"#);
    Ok(())
}
