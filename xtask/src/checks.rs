//! What each command runs.

use std::fs::{self, File};
use std::process::{Child, Command};

use crate::sweep::sweep;
use crate::tools::{
    DENY, FUZZ, LLVM_COV, MACHETE, NEXTEST, Result, Tool, cargo, host, jobs, need, need_nightly, need_target, nightly,
    output, root, step, steps_at_once, steps_to_logs,
};

pub const FUZZ_SECONDS: u32 = 60;
const FUZZ_TARGETS: [&str; 6] = ["qml", "unit_bytes", "native", "qsb", "js", "site"];

/// Without FFI, so that Miri can run them. The part of the tests it runs is small where each takes a minute or more.
const PURE: [(&[&str], &str); 3] =
    [(&["dux-scene", "dux-qml", "dux-qsb"], "1/1"), (&["dux-quick", "dux-engine"], "1/8"), (&["psychoscript"], "1/40")];
/// psychoscript apart, as in [`check`].
const SANITIZED: [&[&str]; 3] = [&["dux-services"], &["dux-qml", "dux-engine", "dux-quick"], &["psychoscript"]];
/// The C ABI.
const FFI: &[&str] = &["dux-qt-runtime"];
/// psychoscript measures its stack by the addresses of locals, which AddressSanitizer would move to the heap.
const ASAN_STACK: &str = "detect_stack_use_after_return=0";

/// psychoscript is tested apart: its default features would turn on serde_json's for all, and the product has neither.
const OURS: [&str; 3] = ["--workspace", "--exclude", "psychoscript"];

fn runtime_graph(native: bool) -> Result {
    let mut tree = cargo(["tree", "--locked", "-p", "dux-qt-runtime", "-e", "normal,build", "--prefix", "none"])?;
    if native {
        tree.args(["--features", "native"]);
    }
    for line in output(&mut tree)?.lines() {
        match line.split_whitespace().next() {
            Some("rune" | "rune-host" | "rune-devtools" | "rune-shell" | "rune-render-fx") => {
                return Err(format!("Rune window host or effects in runtime: {line}"));
            }
            Some("rune-el" | "rune-runtime" | "dux-native") if !native => {
                return Err(format!("native dependency in default runtime: {line}"));
            }
            _ => {}
        }
    }
    Ok(())
}

#[test]
fn no_elements_by_default() {
    runtime_graph(false).unwrap();
}

#[test]
fn native_is_windowless() {
    runtime_graph(true).unwrap();
}

/// What each merge into main gets, in two halves side by side. `check` and `conformance` do the first part of it.
pub fn merged() -> Result {
    need(&[NEXTEST])?;
    let half = (jobs()? / 2).max(1).to_string();
    let quick = steps_at_once(quick_steps()?)?;
    let tests = ["nextest", "run", "--profile", "merged", "--test-threads", &half];
    let mut debug = vec![("clippy", clippy()?)];
    debug.extend(nextest(&tests)?);
    let mut native = cargo(tests.into_iter().chain(OURS))?;
    native
        .args(["--features", "dux-rune/native,dux-qt-runtime/surfaces,dux-qt-runtime/scroll-replay"])
        .args(without_fonts());
    debug.push(("tests with native", native));
    let mut agree = cargo(["test", "--release", "--package", "dux-engine", "--test", "agree"])?;
    agree.env("DUX_AGREE_SEEDS", "3000");
    let mut release =
        vec![("conformance in release", conformance_with(&["--release"], &half)?), ("compiled code and the VM", agree)];
    release.extend(other_systems()?);
    release.push(("conformance", conformance_with(&[], &half)?));
    let session = Session::new()?;
    for (_, command) in debug.iter_mut().chain(&mut release) {
        session.enter(command.env("CARGO_BUILD_JOBS", &half).env("CARGO_INCREMENTAL", "0"));
    }
    let (debug, release) = std::thread::scope(|scope| {
        let release = scope.spawn(|| steps_to_logs(release));
        (steps_to_logs(debug), release.join().expect("the steps in release"))
    });
    every([quick, debug, release, vec![sweep()]].concat())
}

/// Without the user's compositor, buses and sound.
struct Session(std::path::PathBuf);

impl Session {
    fn new() -> Result<Self> {
        // Short, as sockets lie in it.
        let folder = std::env::temp_dir().join(format!("dux-{}", std::process::id()));
        fs::create_dir(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
        }
        Ok(Self(folder))
    }

    fn enter(&self, command: &mut Command) {
        command.env("XDG_RUNTIME_DIR", &self.0);
        for name in ["DISPLAY", "WAYLAND_DISPLAY", "WAYLAND_SOCKET", "DBUS_SESSION_BUS_ADDRESS"] {
            command.env_remove(name);
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn quick_steps() -> Result<Vec<(&'static str, Command)>> {
    runtime_graph(false)?;
    runtime_graph(true)?;
    // What these two look at is the same on every system.
    if cfg!(target_os = "linux") {
        need(&[DENY, MACHETE])?;
    }
    let packages = our_packages()?;
    // Not `--all`, which takes vendor/ along.
    let packages = packages.iter().flat_map(|package| ["--package", package]);
    let mut steps = vec![
        ("fmt", cargo(["fmt", "--check"].into_iter().chain(packages))?),
        ("fmt fuzz", cargo(["fmt", "--manifest-path", "fuzz/Cargo.toml", "--check"])?),
    ];
    let looks: [(Tool, &str, &[&str]); 2] = [
        (DENY, "deny", &["deny", "--locked", "--log-level", "error", "check"]),
        (MACHETE, "machete", &["machete", "--skip-target-dir", "--with-metadata"]),
    ];
    for (tool, name, arguments) in looks {
        if tool.is_here() {
            steps.push((name, cargo(arguments.iter().copied())?));
        } else {
            eprintln!("\nSkipping {name}: {}", tool.how_to_get());
        }
    }
    Ok(steps)
}

fn clippy() -> Result<Command> {
    cargo(["clippy", "--workspace", "--all-targets", "--", "--deny", "warnings"])
}

fn nextest(run: &[&str]) -> Result<Vec<(&'static str, Command)>> {
    let mut ours = cargo(run.iter().copied().chain(OURS))?;
    ours.args(without_fonts());
    let script = cargo(run.iter().copied().chain(["--package", "psychoscript"]))?;
    Ok(vec![("tests", ours), ("tests of psychoscript", script)])
}

pub fn check() -> Result {
    let mut results = steps_at_once(quick_steps()?)?;
    results.push(step("clippy", &mut clippy()?));
    let jobs = jobs()?.to_string();
    if !NEXTEST.is_here() {
        eprintln!("\nTesting with cargo test, without time limits: {}", NEXTEST.how_to_get());
        results.extend(cargo_tests(&jobs)?);
    } else {
        let tests = nextest(&["nextest", "run", "--test-threads", &jobs])?;
        results.extend(tests.into_iter().map(|(name, mut command)| step(name, &mut command)));
    }
    results.push(sweep());
    every(results)
}

/// The same tests as cargo-nextest's.
fn cargo_tests(jobs: &str) -> Result<Vec<Result>> {
    let kinds = ["test", "--no-fail-fast", "--lib", "--bins", "--examples"];
    let threads = ["--", "--test-threads", jobs];
    let others = [&OURS[..], &["--exclude", "dux-rune", "--tests"], &threads].concat();
    let script = [&["--package", "psychoscript", "--tests"], &threads[..]].concat();
    let files = fs::read_dir(root().join("crates/dux-rune/tests")).map_err(|e| format!("dux-rune's tests: {e}"))?;
    let is_test =
        |file: &std::path::PathBuf| file.extension().is_some_and(|e| e == "rs") || file.join("main.rs").is_file();
    let files = files.flatten().map(|file| file.path()).filter(is_test);
    let mut names: Vec<String> =
        files.filter_map(|file| file.file_stem().map(|name| name.to_string_lossy().into_owned())).collect();
    names.sort();
    let fonts = has_fonts();
    let names = names.iter().filter(|name| fonts || *name != "text").flat_map(|name| ["--test", name]);
    let skipped: &[&str] = if fonts {
        &[]
    } else {
        &["--skip", "text::tests::", "--skip", "text::stretch::tests::", "--skip", "text::words::tests::"]
    };
    let mut rune = cargo(kinds.into_iter().chain(["--package", "dux-rune"]).chain(names))?;
    Ok(vec![
        step("tests", &mut cargo(kinds.into_iter().chain(others))?),
        step("tests of dux-rune", rune.args(threads).args(skipped)),
        step("tests of psychoscript", &mut cargo(kinds.into_iter().chain(script))?),
    ])
}

pub fn conformance() -> Result {
    step("conformance", &mut conformance_with(&[], &jobs()?.to_string())?)
}

fn conformance_with(profile: &[&str], jobs: &str) -> Result<Command> {
    let run = ["run", "--package", "dux-conformance"].iter().chain(profile).chain(&["--", "--other-font"]);
    let mut command = cargo(run.copied())?;
    command.env("JOBS", jobs);
    Ok(command)
}

/// Fails with all that failed.
fn every(results: Vec<Result>) -> Result {
    let failures: Vec<String> = results.into_iter().filter_map(Result::err).collect();
    if failures.is_empty() { Ok(()) } else { Err(failures.join("\n")) }
}

fn our_packages() -> Result<Vec<String>> {
    let entries = fs::read_dir(root().join("crates")).map_err(|e| format!("crates: {e}"))?;
    let mut packages: Vec<String> =
        entries.flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
    packages.push("xtask".into());
    packages.sort();
    Ok(packages)
}

/// What compares with Qt's text.
const FONT_TESTS: &str =
    "not (package(dux-rune) and (test(/^text::((stretch|words)::)?tests::/) or test(/^text::native::/) or binary(text))
    or test(=native::tests::variable_font_uses_the_same_optical_size_as_quick)
    or test(=native::tests::every_weight_is_as_wide_as_in_quick))";

fn without_fonts() -> &'static [&'static str] {
    if has_fonts() { &[] } else { &["--filterset", FONT_TESTS] }
}

/// Whether the fonts that text was recorded with are here.
fn has_fonts() -> bool {
    const FONTS: &str = "dux-rune/ref/dux-qml-common/DCommon/assets/fonts";
    let named = std::env::var_os("DUX_TEST_FONTS").is_some();
    if named || std::env::home_dir().is_some_and(|home| home.join(FONTS).is_dir()) {
        return true;
    }
    eprintln!("\nSkipping dux-rune's text tests: they need DUX_TEST_FONTS, dux-qml-common's DCommon/assets/fonts.");
    false
}

pub fn miri(model: Option<&str>) -> Result {
    need(&[NEXTEST])?;
    need_nightly()?;
    match model {
        None => every(vec![miri_model("stacked"), miri_model("tree")]),
        Some(model @ ("stacked" | "tree")) => miri_model(model),
        Some(other) => Err(format!("stacked or tree, not {other}")),
    }
}

fn miri_model(model: &str) -> Result {
    // The tests read files and clocks. The engine's names stay for good.
    let tree = if model == "tree" { " -Zmiri-tree-borrows" } else { "" };
    let flags = format!("-Zmiri-disable-isolation -Zmiri-ignore-leaks -Zmiri-deterministic-floats{tree}");
    let slice = std::env::var("DUX_MIRI_SLICE").ok();
    let run = |(packages, part): (&[&str], &str)| {
        let part = slice.as_deref().filter(|_| part != "1/1").unwrap_or(part);
        let mut command = nightly("miri", ["miri", "nextest", "run", "--test-threads", &jobs()?.to_string()])?;
        command.env("MIRIFLAGS", &flags).args(["--partition", &format!("hash:{part}")]);
        for package in packages {
            command.args(["--package", package]);
        }
        step(&format!("miri, {model} borrows, {part} of {}", packages.join(", ")), &mut command)
    };
    every(PURE.into_iter().map(run).collect())
}

pub fn sanitize(sanitizer: Option<&str>) -> Result {
    need(&[NEXTEST])?;
    need_nightly()?;
    match sanitizer {
        None => every(vec![sanitize_with("address"), sanitize_with("thread")]),
        Some(sanitizer @ ("address" | "thread")) => sanitize_with(sanitizer),
        Some(other) => Err(format!("address or thread, not {other}")),
    }
}

fn sanitize_with(sanitizer: &str) -> Result {
    let ffi = (sanitizer == "address").then_some(FFI);
    every(SANITIZED.into_iter().chain(ffi).map(|packages| sanitize_packages(sanitizer, packages)).collect())
}

fn sanitize_packages(sanitizer: &str, packages: &[&str]) -> Result {
    let target = host()?;
    let jobs = jobs()?.to_string();
    // The standard library too: ThreadSanitizer would miss what it synchronizes.
    let arguments =
        ["nextest", "run", "--profile", "sanitize", "-Zbuild-std", "--target", &target, "--test-threads", &jobs];
    // The engine's names stay for good, also those of threads that have ended.
    let leaks = cfg!(target_os = "linux") && matches!(packages, ["dux-services" | "psychoscript"]);
    let mut command = nightly(sanitizer, arguments)?;
    command
        .env("RUSTFLAGS", format!("-Zsanitizer={sanitizer}"))
        // Without it the instrumented frames are too large for psychoscript's stack budget.
        .env("CARGO_PROFILE_DEV_OPT_LEVEL", "1")
        .env("ASAN_OPTIONS", format!("{ASAN_STACK}:detect_leaks={}", u8::from(leaks)))
        .env("TSAN_OPTIONS", "halt_on_error=1");
    if sanitizer == "thread" {
        // It delivers signals itself, and the crash handler under test needs them as they come.
        command.args(["-E", "not binary(=crash)"]);
    }
    for package in packages {
        command.args(["--package", package]);
    }
    step(&format!("{sanitizer} sanitizer, {}", packages.join(", ")), &mut command)
}

pub fn fuzz(target: Option<&str>, seconds: u32) -> Result {
    need(&[FUZZ])?;
    need_nightly()?;
    let targets = match target {
        None => FUZZ_TARGETS.to_vec(),
        Some(target) if FUZZ_TARGETS.contains(&target) => vec![target],
        Some(other) => return Err(format!("no fuzz target {other}: {}", FUZZ_TARGETS.join(", "))),
    };
    let mut seeds = nightly("fuzz", ["run", "--manifest-path", "fuzz/Cargo.toml", "--bin", "seeds"])?;
    step("fuzz seeds", seeds.env("RUSTFLAGS", "--cfg fuzzing"))?;
    step("fuzz build", &mut fuzz_command("build", None)?)?;
    let mut failed = Vec::new();
    for targets in targets.chunks(jobs()?) {
        eprintln!("\n== fuzz {} for {seconds} s", targets.join(", "));
        let runs: Vec<Result<Child>> = targets.iter().map(|target| start_fuzzing(target, seconds)).collect();
        for (target, run) in targets.iter().zip(runs) {
            // All of them have started by now, so an error ends none of the others.
            let ended = run.and_then(|mut child| child.wait().map_err(|e| format!("fuzz {target}: {e}")));
            match &ended {
                Ok(status) => report_fuzzing(target, status.success()),
                Err(error) => eprintln!("{error}"),
            }
            if !ended.is_ok_and(|status| status.success()) {
                failed.push(*target);
            }
        }
    }
    if failed.is_empty() {
        return Ok(());
    }
    Err(format!("Fuzzing failed in {}. What it found is in fuzz/artifacts.", failed.join(", ")))
}

fn fuzz_command(command: &str, target: Option<&str>) -> Result<Command> {
    let arguments = ["fuzz", command, "--fuzz-dir", "fuzz", "--features", "targets"];
    let mut command = nightly("fuzz", arguments.into_iter().chain(target))?;
    // Memory kept back after it was freed would count towards the limit.
    command.env("ASAN_OPTIONS", format!("{ASAN_STACK}:quarantine_size_mb=16"));
    Ok(command)
}

fn fuzz_log(target: &str) -> std::path::PathBuf {
    root().join("target").join("fuzz").join(format!("{target}.log"))
}

fn start_fuzzing(target: &str, seconds: u32) -> Result<Child> {
    let log = File::create(fuzz_log(target)).map_err(|e| format!("fuzz {target}: {e}"))?;
    let mut command = fuzz_command("run", Some(target))?;
    command.args(["--", &format!("-max_total_time={seconds}"), "-timeout=20", "-rss_limit_mb=2048"]);
    let words = root().join("fuzz/dict").join(format!("{}.dict", if target == "site" { "js" } else { target }));
    if words.exists() {
        command.arg(format!("-dict={}", words.display()));
    }
    let output = log.try_clone().map_err(|e| format!("fuzz {target}: {e}"))?;
    command.stdout(output).stderr(log).spawn().map_err(|e| format!("fuzz {target}: {e}"))
}

fn report_fuzzing(target: &str, passed: bool) {
    let log = fs::read(fuzz_log(target)).unwrap_or_default();
    let log = String::from_utf8_lossy(&log);
    let telling = |line: &&str| {
        let marks = ["panicked at", "ERROR:", "SUMMARY:", "Done ", "Test unit written to"];
        marks.iter().any(|mark| line.contains(mark))
    };
    eprintln!("{target}: {}", if passed { "passed" } else { "FAILED" });
    log.lines().filter(telling).for_each(|line| eprintln!("  {line}"));
}

pub fn coverage() -> Result {
    need(&[NEXTEST, LLVM_COV])?;
    let jobs = jobs()?.to_string();
    step("coverage, clean", &mut cargo(["llvm-cov", "clean", "--workspace"])?)?;
    let run = ["llvm-cov", "--no-report", "nextest", "--test-threads", &jobs];
    let tests = every(vec![
        step("coverage", cargo(run.into_iter().chain(OURS))?.args(without_fonts())),
        step("coverage of psychoscript", &mut cargo(run.into_iter().chain(["--package", "psychoscript"]))?),
    ]);
    let report = ["llvm-cov", "report", "--html", "--ignore-filename-regex", "xtask/"];
    step("coverage, report", &mut cargo(report)?)?;
    eprintln!("The report is target/llvm-cov/html/index.html.");
    tests
}

/// What the tests here never compile. Clippy needs no linker for it.
fn other_systems() -> Result<Vec<(&'static str, Command)>> {
    let mut steps = Vec::new();
    for (name, target) in [
        ("clippy for macOS", "aarch64-apple-darwin"),
        ("clippy for Linux", "x86_64-unknown-linux-gnu"),
        ("clippy for Windows", "x86_64-pc-windows-msvc"),
    ] {
        if target == host()? {
            continue;
        }
        need_target(target)?;
        let mut clippy = cargo(["clippy", "--workspace", "--target", target])?;
        // Apart, as it would wait for the tests' build otherwise.
        clippy.env("CARGO_TARGET_DIR", root().join("target/systems"));
        // Nobody runs its tests yet, so nothing else would notice that they don't compile.
        if target.contains("windows") {
            clippy.arg("--all-targets");
        }
        clippy.args(["--", "--deny", "warnings"]);
        steps.push((name, clippy));
    }
    Ok(steps)
}

pub fn all() -> Result {
    // The slowest last.
    let systems = other_systems()?.into_iter().map(|(name, mut command)| step(name, &mut command)).collect();
    let results = [check(), conformance(), every(systems), fuzz(None, FUZZ_SECONDS), sanitize(None), miri(None)];
    every(results.into())
}

/// The crate's test compares compiled programs with the VM. This one also runs them on Qt.
pub fn programs(args: &[&str]) -> Result {
    generated("programs_do_as_on_qt", "QML programs", args, 0)
}

/// As many programs a night, from seeds that no other night has. The seeds of the usual run stay below them.
pub fn new_programs() -> Result {
    const COUNT: u64 = 2048;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?;
    let first = now.as_secs() / 86400 * COUNT;
    let args = [&*first.to_string(), &COUNT.to_string()];
    // One in a hundred programs with rows differs in a way that is noted. Twice as many tell of something else.
    let rows = generated("rows_come_and_go_as_on_qt", "programs with rows", &args, COUNT / 50);
    programs(&args).and(rows)
}

/// The same with views whose rows come and go.
pub fn rows(args: &[&str]) -> Result {
    generated("rows_come_and_go_as_on_qt", "programs with rows", args, 0)
}

/// `noted` of them may differ from Qt.
fn generated(test: &str, what: &str, args: &[&str], noted: u64) -> Result {
    let parse = |arg: &str| arg.parse::<u64>().map_err(|_| format!("expected a nonnegative integer, got {arg}"));
    let first = args.first().map_or(Ok(0), |s| parse(s))?;
    let count = args.get(1).map_or(Ok(if args.is_empty() { 256 } else { 1 }), |s| parse(s))?;
    if count == 0 {
        return Err("give a positive number of programs".into());
    }
    let mut command = cargo([
        "test",
        "-p",
        "dux-conformance",
        "--test",
        "programs",
        "--",
        "--exact",
        test,
        "--ignored",
        "--nocapture",
    ])?;
    command.env("DUX_PROGRAM_SEED", first.to_string()).env("DUX_PROGRAM_COUNT", count.to_string());
    command.env("DUX_PROGRAM_NOTED", noted.to_string());
    step(&format!("{count} generated {what} from seed {first}"), &mut command)
}
