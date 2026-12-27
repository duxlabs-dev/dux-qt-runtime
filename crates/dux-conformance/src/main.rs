//! `dux-conformance [-v] [--compare-plans NAME=first,second] [--other-font] [group | group/start of name]...` runs cases of tests/conformance, each in a process of its own.
//!
//! `known.txt` beside the cases lists those that don't pass yet. The run fails when another one does, or when one of
//! them passes and is still listed. `known.macos.txt` adds those of macOS.
//!
//! `--other-font` runs each case once more with another default font, and fails for one whose output changes: it would
//! not pass on another system. `default_font.txt` lists cases that run only with the default font.

#[cfg(test)]
mod access;
#[cfg(test)]
mod editing;
mod input;
mod missing;
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
mod scripted;

use dux_conformance::{desktop, files, root};
use std::cell::Cell;
use std::io::Read;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use dux_engine::builtin::Level;
use dux_engine::{Engine, SigId, Value};

use dux_quick::host::Host;

/// Set, a case runs with another default font, as on another system.
const OTHER_FONT: &str = "DUX_OTHER_FONT";

/// Ends a case that hangs. `quick/gridview_remove_places` needs over four seconds of a processor in a debug build.
const LIMIT: Duration = Duration::from_secs(30);

/// Replaces addresses, which differ from run to run: `Item(0x12` becomes `Item(0xN`.
fn plain(text: &str, root: &str) -> String {
    let mut text = text.replace(&format!("{root}/"), "/conformance/");
    // A path has no slash ahead of the drive.
    if cfg!(windows) {
        text = text.replace(&format!("{}/", root.trim_start_matches('/')), "/conformance/");
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = &*text;
    while let Some(at) = rest.find("(0x") {
        let (before, after) = rest.split_at(at + 3);
        out.push_str(before);
        let digits = after.find(|c: char| !c.is_ascii_hexdigit()).unwrap_or(after.len());
        if digits > 0 && before[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
            out.push('N');
            rest = &after[digits..];
        } else {
            rest = after;
        }
    }
    out + rest
}

#[cfg(not(target_os = "macos"))]
fn rest(time: Duration) {
    #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
    if scripted::advance(time) {
        return;
    }
    std::thread::sleep(time);
}

/// Serves the main queue meanwhile, without which AVFoundation plays nothing.
#[cfg(target_os = "macos")]
fn rest(time: Duration) {
    use objc2_core_foundation::{CFRunLoop, CFRunLoopRunResult, CFString};
    let mode = CFString::from_static_str("kCFRunLoopDefaultMode");
    let started = Instant::now();
    if CFRunLoop::run_in_mode(Some(&mode), time.as_secs_f64(), true) == CFRunLoopRunResult::Finished {
        std::thread::sleep(time.saturating_sub(started.elapsed()));
    }
}

fn register(engine: &Engine) {
    dux_quick::register(engine);
    dux_qt_labs::register(engine);
    dux_pdf::register(engine);
    dux_multimedia::register(engine);
    dux_controls::register(engine);
    dux_test::register(engine);
}

fn one(path: &Path, fail: fn(&str)) -> ExitCode {
    #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
    let _clock = scripted::start(path);
    let root = files::in_url(&root());
    let engine = Engine::new(files::Files(std::env::var_os("QML_IMPORT_PATH").map(Into::into)));
    let desktop = desktop::Desktop::new(&self::root().join("fonts"));
    let mut host = Host::new(desktop.clone());
    if std::env::var_os(OTHER_FONT).is_some_and(|v| !v.is_empty()) {
        let font = &mut host.application.font;
        (font.families, font.pixel_size) = (vec!["DM Serif Display".into()], 23.0);
        dux_engine::valuetype::set_base_font(font.clone().into());
    }
    engine.provide(Rc::new(host));
    let vars = std::env::vars_os().filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)));
    engine.provide(Rc::new(dux_qt_labs::LabsConfig::new(vars, std::env::current_dir().unwrap_or_default())));
    // As the apps: a main thread has 8 MiB.
    engine.set_stack(6 << 20);
    register(&engine);
    let r = root.clone();
    engine.on_warning(move |e| println!("W {}", plain(&e.to_string(), &r)));
    let r = root.clone();
    engine.on_log(move |level, text| {
        let mark = if matches!(level, Level::Debug | Level::Info) { "" } else { "W " };
        println!("{mark}{}", plain(text, &r));
    });
    let ended = Rc::new(Cell::new(false));
    let end = ended.clone();
    engine.on_quit(move |_| end.set(true));
    let made = match engine.create(&files::url_of(path)) {
        Ok(o) => o,
        Err(all) => {
            all.iter().for_each(|e| fail(&plain(&e.to_string(), &root)));
            return ExitCode::FAILURE;
        }
    };
    let done = made.ty().slot(dux_engine::Atom::new("done"));
    if let Some(slot) = done {
        let end = ended.clone();
        made.on(SigId::changed(slot), move |o, _| end.set(end.get() || o.flag(slot)));
        ended.set(ended.get() || matches!(made.get(slot), Value::Bool(true)));
    }
    let mut script = input::Script::of(&made, &desktop);
    let seconds = made.ty().slot(dux_engine::Atom::new("seconds")).map_or(10, |slot| made.get(slot).number() as u64);
    let started = Instant::now();
    while !ended.get() {
        if started.elapsed() > Duration::from_secs(seconds) {
            fail("no Qt.quit() or done");
            return ExitCode::FAILURE;
        }
        let due = [engine.next_due(), desktop.next_due(), script.next_due()];
        let wait = due.into_iter().flatten().min().map(|t| t.saturating_duration_since(Instant::now()));
        rest(wait.unwrap_or(Duration::from_millis(5)).min(Duration::from_millis(50)));
        // A late timer finds a window that was shown before it with its size, as on Qt.
        engine.poll_posted();
        desktop.turn();
        engine.poll();
        desktop.turn();
        if script.turn() {
            ended.set(true);
        }
    }
    // The pointer leaves a window that goes.
    desktop.leave();
    made.destroy();
    engine.shut_down();
    ExitCode::SUCCESS
}

struct Outcome {
    name: String,
    ok: bool,
    different: bool,
    report: String,
}

struct Transcript {
    status: Option<std::process::ExitStatus>,
    out: String,
    err: String,
}

fn observe(me: &Path, root: &Path, case: &Path, setting: Option<(&str, &str)>) -> Transcript {
    let mut cmd = Command::new(me);
    if let Some((key, value)) = setting {
        cmd.env(key, value);
    }
    let mut child = cmd
        .arg("--one")
        .arg(case)
        .env("TZ", "UTC")
        .env("LC_ALL", "C.UTF-8")
        .env("FONTCONFIG_FILE", root.join("fonts.conf"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("this program can start itself");
    let read = |s: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = s.map(|mut s| s.read_to_end(&mut b));
            String::from_utf8_lossy(&b).into_owned()
        })
    };
    let out = read(child.stdout.take().map(|s| Box::new(s) as _));
    let err = read(child.stderr.take().map(|s| Box::new(s) as _));
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if started.elapsed() < LIMIT => std::thread::sleep(Duration::from_millis(2)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
    Transcript { status, out, err }
}

fn run(me: &Path, root: &Path, name: &str, compare: Option<(&str, &str, &str)>) -> Outcome {
    let case = root.join(name).with_extension("qml");
    // Where Qt differs on macOS, a case has a transcript of its own for it.
    let own = root.join(name).with_extension("macos.out");
    let out = if cfg!(target_os = "macos") && own.exists() { own } else { case.with_extension("out") };
    let want = std::fs::read_to_string(out).unwrap_or_default();
    let Transcript { status, out, err } = observe(me, root, &case, compare.map(|(k, _, b)| (k, b)));
    if let Some((key, a, b)) = compare {
        let old = observe(me, root, &case, Some((key, a)));
        if old.status != status || old.out != out {
            let mut report = format!("    {key}={a} {:?} vs {key}={b} {status:?}\n", old.status);
            for (value, diagnostics) in [(a, &old.err), (b, &err)] {
                for line in diagnostics.lines().take(6) {
                    report += &format!("    {key}={value} ! {line}\n");
                }
            }
            for line in diff(&old.out, &out) {
                report += &format!("    {line}\n");
            }
            return Outcome { name: name.into(), ok: false, different: true, report };
        }
    }
    let ok = status.is_some_and(|s| s.success()) && out == want;
    let mut report = String::new();
    if !ok {
        for l in diff(&want, &out) {
            report += &format!("    {l}\n");
        }
        for l in err.lines().take(6) {
            report += &format!("    ! {l}\n");
        }
        if status.is_none() {
            report += "    ! took too long\n";
        }
    }
    Outcome { name: name.into(), ok, different: false, report }
}

/// Lines only one side has, in order.
fn diff(want: &str, got: &str) -> Vec<String> {
    let (a, b): (Vec<_>, Vec<_>) = (want.lines().collect(), got.lines().collect());
    let mut len = vec![vec![0u32; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            len[i][j] = if a[i] == b[j] { len[i + 1][j + 1] + 1 } else { len[i + 1][j].max(len[i][j + 1]) };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            (i, j) = (i + 1, j + 1);
        } else if i < a.len() && (j == b.len() || len[i + 1][j] >= len[i][j + 1]) {
            out.push(format!("- {}", a[i]));
            i += 1;
        } else {
            out.push(format!("+ {}", b[j]));
            j += 1;
        }
    }
    out
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--missing") {
        return missing::run(&args[1..]);
    }
    if args.first().is_some_and(|a| a == "--one") {
        return one(Path::new(&args[1]), |e| eprintln!("{e}"));
    }
    // Several in one process, each with an end that can be told from what they print.
    if args.first().is_some_and(|a| a == "--each") {
        for path in &args[1..] {
            _ = one(Path::new(path), |e| println!("! {e}"));
            println!("\u{1e}");
        }
        return ExitCode::SUCCESS;
    }
    let loud = args.iter().any(|a| a == "-v");
    args.retain(|a| a != "-v");
    let spec = args.iter().position(|a| a == "--compare-plans").map(|i| {
        args.remove(i);
        if i < args.len() { args.remove(i) } else { String::new() }
    });
    let other_font = args.iter().position(|a| a == "--other-font").map(|i| args.remove(i)).is_some();
    if other_font && spec.is_some() {
        eprintln!("--other-font and --compare-plans each compare two runs");
        return ExitCode::FAILURE;
    }
    let compare = if other_font {
        Some((OTHER_FONT, "", "1"))
    } else if let Some(spec) = spec.as_deref() {
        let Some((key, (a, b))) = spec
            .split_once('=')
            .and_then(|(k, v)| Some((k, v.split_once(',')?)))
            .filter(|(key, (a, b))| !key.is_empty() && a != b)
        else {
            eprintln!("expected --compare-plans NAME=first,second");
            return ExitCode::FAILURE;
        };
        Some((key, a, b))
    } else {
        None
    };
    let root = root();
    let mut cases = Vec::new();
    for group in std::fs::read_dir(&root).expect("the cases can be read").flatten().filter(|d| d.path().is_dir()) {
        for f in std::fs::read_dir(group.path()).expect("the cases of a group can be read").flatten() {
            let p = f.path();
            if p.extension().is_some_and(|e| e == "qml") && p.with_extension("out").exists() {
                let name = p.strip_prefix(&root).unwrap_or(&p).with_extension("").display().to_string();
                let name = if cfg!(windows) { name.replace('\\', "/") } else { name };
                let picked = |a: &String| name == a.trim_end_matches(".qml") || name.starts_with(&**a);
                if args.is_empty() || args.iter().any(picked) {
                    cases.push(name);
                }
            }
        }
    }
    cases.sort();
    if cases.is_empty() {
        eprintln!("no case matches {}", args.join(" "));
        return ExitCode::FAILURE;
    }
    let mut known = std::fs::read_to_string(root.join("known.txt")).unwrap_or_default();
    if cfg!(target_os = "macos") {
        known += &std::fs::read_to_string(root.join("known.macos.txt")).unwrap_or_default();
    }
    let known: Vec<&str> = known.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    let own_font = std::fs::read_to_string(root.join("default_font.txt")).unwrap_or_default();
    let own_font: Vec<&str> = own_font.lines().map(str::trim).collect();
    let me = std::env::current_exe().expect("this program has a path");
    let (next, all) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    let jobs = std::env::var("JOBS").ok().and_then(|n| n.parse().ok()).filter(|n| *n > 0).unwrap_or(5);
    std::thread::scope(|s| {
        for _ in 0..jobs {
            s.spawn(|| {
                while let Some(name) = cases.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let r = run(&me, &root, name, compare.filter(|_| !other_font || !own_font.contains(&&**name)));
                    all.lock().expect("no run panics while it holds this").push(r);
                }
            });
        }
    });
    let mut all = all.into_inner().expect("no run panics while it holds this");
    all.sort_by(|a, b| a.name.cmp(&b.name));
    let mut bad = 0;
    for r in &all {
        let listed = known.contains(&&*r.name);
        if r.different {
            println!(
                "{} {}\n{}",
                if other_font { "MEASURES THE DEFAULT FONT" } else { "SWITCH DIFFERENCE" },
                r.name,
                r.report
            );
            bad += 1;
        } else if r.ok && listed {
            println!("PASSES NOW {} (take it out of the known ones)", r.name);
            bad += 1;
        } else if !r.ok && (!listed || loud) {
            println!("{} {}\n{}", if listed { "known" } else { "FAIL" }, r.name, r.report);
            bad += usize::from(!listed);
        }
    }
    let passed = all.iter().filter(|r| r.ok).count();
    println!("{passed} of {} pass", all.len());
    if bad == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
