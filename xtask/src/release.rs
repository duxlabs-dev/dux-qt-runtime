//! Train and use a native distribution build.
use std::env;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use crate::memory;
use crate::tools::{Result, cargo, jobs, root, rustc, step};

#[derive(Debug, PartialEq)]
enum Training {
    Configs(Vec<PathBuf>),
    Profile(PathBuf),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Layout {
    pack: bool,
    order: bool,
}

fn parse(args: &[&str]) -> Result<(bool, Layout, Training)> {
    let usage = "cargo xtask release --pgo [--low-memory | --order-code] [--pack-relocations] [--train <config> ... | --use-profile <file>]";
    let ["--pgo", rest @ ..] = args else { return Err(usage.into()) };
    let (low, rest) = match rest {
        ["--low-memory", rest @ ..] => (true, rest),
        _ => (false, rest),
    };
    let (order, rest) = match rest {
        ["--order-code", rest @ ..] if !low => (true, rest),
        _ => (false, rest),
    };
    let (pack, mut rest) = match rest {
        ["--pack-relocations", rest @ ..] => (true, rest),
        _ => (false, rest),
    };
    let layout = Layout { pack, order };
    if let ["--use-profile", path] = rest
        && !path.is_empty()
        && !path.starts_with('-')
    {
        return Ok((low, layout, Training::Profile(PathBuf::from(path))));
    }
    let mut configs = vec![root().join("tests/perf/Train.qml")];
    while let ["--train", path, tail @ ..] = rest {
        if path.starts_with('-') || path.is_empty() {
            return Err(usage.into());
        }
        configs.push(PathBuf::from(path));
        rest = tail;
    }
    if rest.is_empty() { Ok((low, layout, Training::Configs(configs))) } else { Err(usage.into()) }
}

fn profdata(libdir: &Path) -> Result<PathBuf> {
    let tool = libdir.with_file_name("bin").join("llvm-profdata");
    if tool.is_file() {
        Ok(tool)
    } else {
        Err(format!("Missing {}. Install it with\n  rustup component add llvm-tools", tool.display()))
    }
}

#[cfg(unix)]
fn native_code(args: &[std::ffi::OsString], primary: bool) -> bool {
    let Some(name) = args.windows(2).find(|a| a[0] == "--crate-name").and_then(|a| a[1].to_str()) else { return false };
    if name == "build_script_build" || args.windows(2).any(|a| a[0] == "--crate-type" && a[1] == "proc-macro") {
        return false;
    }
    primary || name.starts_with("rune_") || name.starts_with("dux_")
}

#[cfg(unix)]
pub fn instrument(dir: std::ffi::OsString, temporal: bool) -> std::process::ExitCode {
    use std::os::unix::process::CommandExt;
    let mut args = env::args_os().skip(1);
    let Some(compiler) = args.next() else { return std::process::ExitCode::FAILURE };
    let args: Vec<_> = args.collect();
    let mut command = Command::new(compiler);
    command.args(&args);
    let selected = if temporal {
        native_code(&args, env::var_os("CARGO_PRIMARY_PACKAGE").is_some())
    } else {
        args.iter().any(|a| a == "--target")
            && env::var_os("CARGO_MANIFEST_DIR").is_some_and(|p| Path::new(&p).starts_with(root().join("crates")))
    };
    if selected {
        let mut flag = std::ffi::OsString::from("-Cprofile-generate=");
        flag.push(dir);
        command.arg(flag).arg(if temporal {
            "-Cllvm-args=-pgo-temporal-instrumentation"
        } else {
            "-Cllvm-args=-vp-counters-per-site=1"
        });
    }
    let error = command.exec();
    eprintln!("Cannot run rustc. {error}");
    std::process::ExitCode::FAILURE
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Fat,
    Thin,
}

impl Mode {
    fn required(self, generate: bool) -> u64 {
        match (self, generate) {
            // More than twice what all of its compilers took together: 1.8 GiB.
            (Self::Thin, _) => 4,
            (Self::Fat, true) => 19,
            (Self::Fat, false) => 11,
        }
    }

    fn choose(free: u64, force: bool, training: &Training) -> Self {
        let thin = match training {
            Training::Configs(_) => free < Self::Fat.required(true) * 1024,
            Training::Profile(path) => path.file_name().is_some_and(|s| s.to_string_lossy().starts_with("thin-")),
        };
        if force || thin { Self::Thin } else { Self::Fat }
    }
}

#[derive(Clone, Copy)]
enum Output {
    Trainer,
    Library,
    Program,
}

// Keep these flags on the final link. GNU ld on aarch64 can silently ignore packing.
pub fn pack_relocations(command: &mut Command) {
    command.args(["--", "-Clink-arg=-fuse-ld=lld", "-Clink-arg=-Wl,-z,pack-relative-relocs"]);
}

fn build(host: &str, target: &Path, output: Output, path: &Path, jobs: &str, mode: Mode, layout: Layout) -> Result {
    // A separate bin target also needs an rlib, changing dependency symbol hashes.
    let generate = matches!(output, Output::Trainer);
    let flag = if generate { "generate" } else { "use" };
    let kind = if matches!(output, Output::Library) { "cdylib" } else { "bin" };
    let mut command = cargo(["rustc", "--lib", "--crate-type", kind])?;
    command.args(["--locked", "--profile", "dist", "--target", host, "-p", "dux-qt-runtime"]);
    command.arg("--target-dir").arg(target).env("CARGO_BUILD_JOBS", jobs);
    if mode == Mode::Thin {
        // Cargo includes the LTO setting in crate hashes. Use the same
        // profile twice and turn LTO off only at rustc for the training run.
        command.env("CARGO_PROFILE_DIST_LTO", "thin").env("CARGO_PROFILE_DIST_CODEGEN_UNITS", "16");
    }
    if mode == Mode::Thin && generate {
        command
            .env("DUX_PGO_INSTRUMENT", path)
            .env("RUSTC_WRAPPER", env::current_exe().map_err(|e| e.to_string())?)
            .env("CARGO_ENCODED_RUSTFLAGS", "-Clinker-plugin-lto=no\x1f-Clto=off");
    } else {
        command.env("CARGO_ENCODED_RUSTFLAGS", format!("-Cprofile-{flag}={}", path.display()));
    }
    if layout.pack {
        pack_relocations(&mut command);
    } else if layout.order {
        command.args(["--", "-Clink-arg=-fuse-ld=lld"]);
    }
    if layout.order {
        eprintln!("Grouping code reached in training with LLD.");
        let tools = PathBuf::from(rustc(&["--print", "target-libdir"])?).with_file_name("bin");
        command
            .env("DUX_PGO_ORDER", path)
            .env("DUX_PGO_TOOLS", tools)
            .arg(format!("-Clinker={}", env::current_exe().map_err(|e| e.to_string())?.display()))
            .arg("-Clinker-flavor=gcc");
    }
    eprintln!("Building dist for {host} with {jobs} jobs (profile-{flag})");
    memory::build(&mut command, mode.required(generate))
}

fn train(program: &Path, config: &Path, dir: &Path, builtin: bool, until: &str) -> io::Result<PathBuf> {
    // A real shell may run indefinitely. Stop it through its own IPC so LLVM flushes its counters.
    let profile = dir.join("training.profraw");
    let mut command = Command::new("nice");
    command
        .args(["-n", "10"])
        .arg(program)
        .current_dir(dir)
        .env_clear()
        .env("PATH", env::var_os("PATH").unwrap_or_default())
        .env("HOME", dir)
        .env("XDG_RUNTIME_DIR", dir)
        .env("QT_QPA_PLATFORM", "headless")
        .env("DBUS_SYSTEM_BUS_ADDRESS", format!("unix:path={}/bus", dir.display()))
        .env("DUX_TRAIN_UNTIL", until)
        .env("LLVM_PROFILE_FILE", &profile);
    let mut child = command.args(["--no-color", "-p"]).arg(config).spawn()?;
    let start = Instant::now();
    let mut close_at = Duration::from_secs(8);
    loop {
        if let Some(status) = child.try_wait()? {
            return if status.success() {
                Ok(profile)
            } else {
                Err(io::Error::other(format!("training exited with {status}")))
            };
        }
        if !builtin && start.elapsed() >= close_at {
            let status = Command::new(program)
                .args(["kill", "--pid", &child.id().to_string()])
                .env_clear()
                .env("HOME", dir)
                .env("XDG_RUNTIME_DIR", dir)
                .env("LLVM_PROFILE_FILE", dir.join("stop.profraw"))
                .status();
            close_at = if status.is_ok_and(|s| s.success()) {
                Duration::MAX
            } else {
                start.elapsed() + Duration::from_secs(2)
            };
        }
        if start.elapsed() >= Duration::from_secs(90) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::other("training did not finish in 90 seconds"));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Does the work in a folder of its own and removes it.
fn in_folder<T>(work: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
    // Short enough for the IPC socket on macOS too.
    let dir = PathBuf::from(format!("/tmp/dux-pgo-{}", std::process::id()));
    #[cfg_attr(not(unix), expect(unused_mut, reason = "only Unix has a mode to set"))]
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let result = work(&dir);
    let _ = fs::remove_dir_all(dir);
    result
}

fn collect(tool: &Path, program: &Path, configs: &[PathBuf], output: &Path, jobs: &str) -> Result {
    in_folder(|dir| {
        let mut merge = Command::new(tool);
        merge.args(["merge", "-j", jobs, "-o"]).arg(output);
        for (i, config) in configs.iter().enumerate() {
            let home = dir.join(i.to_string());
            fs::create_dir(&home).map_err(|e| e.to_string())?;
            eprintln!("Training on {}", config.display());
            let profile =
                train(program, config, &home, i == 0, "").map_err(|e| format!("{}: {e}", config.display()))?;
            if !profile.is_file() {
                return Err(format!("No profile from {}", config.display()));
            }
            merge.arg(profile);
        }
        step("Merge profiles", &mut merge)
    })
}

/// When a program runs each function: at its start, as things open, while idle or in a frame of scrolling.
#[cfg(unix)]
fn uses(tool: &Path, program: &Path) -> Result<String> {
    let config = root().join("tests/perf/order/Order.qml");
    in_folder(|dir| {
        let mut profiles = Vec::new();
        for (i, until) in crate::order::RUNS.iter().enumerate() {
            eprintln!("Training the order: {until}");
            let profile = train(program, &config, dir, true, until).map_err(|e| format!("{until}: {e}"))?;
            let kept = dir.join(format!("{i}.profraw"));
            fs::rename(profile, &kept).map_err(|e| format!("No profile from {until}: {e}"))?;
            profiles.push(kept);
        }
        crate::order::sort(tool, &profiles)
    })
}

// Preserve each training run for replay. Rewriting an unchanged file invalidates rustc dep-info.
// Cargo doesn't know of the order, so another one gives the profile another name.
fn profile_path(folder: &Path, bytes: &[u8], uses: Option<&[u8]>, mode: Mode) -> PathBuf {
    let mut hash = DefaultHasher::new();
    bytes.hash(&mut hash);
    if let Some(uses) = uses {
        uses.hash(&mut hash);
    }
    let prefix = if mode == Mode::Thin { "thin-" } else { "" };
    folder.join(format!("{prefix}{:016x}.profdata", hash.finish()))
}

pub fn run(args: &[&str]) -> Result {
    crate::notices::write(&dist(args, false)?)
}

pub fn dist(args: &[&str], program: bool) -> Result<PathBuf> {
    let (low, layout, training) = parse(args)?;
    let host = crate::tools::host()?;
    if !matches!(host.as_str(), "aarch64-unknown-linux-gnu" | "x86_64-unknown-linux-gnu" | "aarch64-apple-darwin") {
        return Err(format!("Unsupported distribution host {host}"));
    }
    if (layout.pack || layout.order) && !host.ends_with("-linux-gnu") {
        return Err("--pack-relocations and --order-code require Linux".into());
    }
    if layout.pack {
        eprintln!("Packing relative relocations with LLD. The runtime requires glibc 2.36 or later.");
    }
    let tool = profdata(Path::new(&rustc(&["--print", "target-libdir"])?))?;
    let free = memory::available()?;
    let mode = Mode::choose(free, low, &training);
    if layout.order && mode != Mode::Fat {
        return Err("--order-code needs a fat PGO build. Omit it for low-memory builds.".into());
    }
    let choice = match mode {
        Mode::Thin => "low-memory build with ThinLTO",
        Mode::Fat => "fat LTO with one codegen unit",
    };
    eprintln!("{free} MiB available. Selected {choice}.");
    let jobs = match env::var("CARGO_BUILD_JOBS") {
        Ok(value) => value
            .parse::<std::num::NonZeroUsize>()
            .map_err(|_| format!("CARGO_BUILD_JOBS must be positive, got {value}"))?
            .to_string(),
        Err(_) => jobs()?.to_string(),
    };
    // Cargo's jobserver also bounds the number of concurrent ThinLTO workers.
    let jobs = if mode == Mode::Thin && jobs != "1" { "2".to_owned() } else { jobs };
    let target = env::current_dir()
        .map_err(|e| e.to_string())?
        .join(env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| root().join("target").into()));
    let folder = target.join("pgo").join(&host);
    let dist = target.join(&host).join("dist");
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let lock = fs::File::create(folder.join("lock")).map_err(|e| e.to_string())?;
    lock.try_lock().map_err(|e| format!("Cannot lock {}: {e}", folder.display()))?;
    let (source, uses) = match training {
        Training::Profile(path) => {
            step("Check saved profile", Command::new(&tool).arg("show").arg(&path))?;
            let order = path.with_extension("order");
            let uses = layout
                .order
                .then(|| fs::read(&order).map_err(|e| format!("Keep {} beside the profile: {e}", order.display())));
            (path, uses.transpose()?)
        }
        Training::Configs(configs) => {
            let configs = configs
                .into_iter()
                .map(|p| p.canonicalize().map_err(|e| format!("{}: {e}", p.display())))
                .collect::<Result<Vec<_>>>()?;
            let instrument = target.join("pgo/instrument");
            build(&host, &instrument, Output::Trainer, &folder.join("raw"), &jobs, mode, Layout::default())?;
            let temp = folder.join("merged.profdata");
            let program = instrument.join(&host).join("dist/dux_qt_runtime");
            collect(&tool, &program, &configs, &temp, &jobs)?;
            #[cfg(unix)]
            let uses = layout.order.then(|| uses(&tool, &program)).transpose()?.map(String::into_bytes);
            #[cfg(not(unix))]
            let uses = None;
            (temp, uses)
        }
    };
    let bytes = fs::read(&source).map_err(|e| format!("{}: {e}", source.display()))?;
    let profile = profile_path(&folder, &bytes, uses.as_deref(), mode);
    for (path, bytes) in [(profile.clone(), Some(bytes)), (profile.with_extension("order"), uses)] {
        if let Some(bytes) = bytes
            && !fs::read(&path).is_ok_and(|saved| saved == bytes)
        {
            fs::write(&path, bytes).map_err(|e| e.to_string())?;
        }
    }
    eprintln!("Profile {}", profile.display());
    build(&host, &target, Output::Library, &profile, &jobs, mode, layout)?;
    if program {
        build(&host, &target, Output::Program, &profile, &jobs, mode, layout)?;
    }
    eprintln!("Distribution {}", dist.display());
    Ok(dist)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(unix)]
    fn native_profile_covers_the_app_and_tree() {
        let selected = |name: &str, kind: &str, app| {
            native_code(&["--crate-name".into(), name.into(), "--crate-type".into(), kind.into()], app)
        };
        assert!(selected("calendar", "bin", true));
        assert!(selected("rune_runtime", "lib", false));
        assert!(selected("dux_native", "lib", false));
        assert!(!selected("dux_native_derive", "proc-macro", false));
        assert!(!selected("build_script_build", "bin", true));
        assert!(!selected("serde", "lib", false));
        assert!(!native_code(&["-vV".into()], true));
    }

    #[test]
    fn trains_on_the_repository_first() {
        let config = root().join("tests/perf/Train.qml");
        assert!(config.is_file());
        assert_eq!(parse(&["--pgo"]), Ok((false, Layout::default(), Training::Configs(vec![config.clone()]))));
        assert_eq!(
            parse(&["--pgo", "--train", "shell.qml", "--train", "a b.qml"]),
            Ok((false, Layout::default(), Training::Configs(vec![config, "shell.qml".into(), "a b.qml".into()])))
        );
        assert_eq!(
            parse(&["--pgo", "--use-profile", "p"]),
            Ok((false, Layout::default(), Training::Profile("p".into())))
        );
    }

    #[test]
    fn packing_is_opt_in_for_either_build() {
        for low in [false, true] {
            let mut args = vec!["--pgo"];
            if low {
                args.push("--low-memory");
            }
            args.extend(["--pack-relocations", "--use-profile", "p"]);
            assert_eq!(parse(&args), Ok((low, Layout { pack: true, order: false }, Training::Profile("p".into()))));
        }
        assert!(parse(&["--pgo", "--pack-relocations", "--pack-relocations"]).is_err());
    }

    #[test]
    fn ordering_can_be_used_without_raising_the_glibc_floor() {
        for pack in [false, true] {
            let mut args = vec!["--pgo", "--order-code"];
            if pack {
                args.push("--pack-relocations");
            }
            args.extend(["--use-profile", "p"]);
            assert_eq!(parse(&args), Ok((false, Layout { pack, order: true }, Training::Profile("p".into()))));
        }
        assert!(parse(&["--pgo", "--low-memory", "--order-code"]).is_err());
    }

    #[test]
    fn refuses_ambiguous_or_missing_arguments() {
        for args in [
            &[][..],
            &["--train", "config"],
            &["--pgo", "--train"],
            &["--pgo", "--train", "--pgo"],
            &["--pgo", "--use-profile", "profile", "--train", "config"],
            &["--pgo", "--use-profile", ""],
            &["--pgo", "--unknown"],
        ] {
            assert!(parse(args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn profile_changes_invalidate_the_build() {
        let folder = Path::new("target dir/pgo/host");
        let p = profile_path(folder, b"one", None, Mode::Fat);
        assert_eq!(p.parent(), Some(folder));
        assert_eq!(p, profile_path(folder, b"one", None, Mode::Fat));
        assert_ne!(p, profile_path(folder, b"two", None, Mode::Fat));
        assert_ne!(p, profile_path(folder, b"one", Some(b"order"), Mode::Fat));
        assert_eq!(p.extension().unwrap(), "profdata");
    }

    #[test]
    fn memory_selects_training_and_replay_preserves_crate_hashes() {
        let (_, _, configs) = parse(&["--pgo"]).unwrap();
        assert_eq!(Mode::choose(19 * 1024, false, &configs), Mode::Fat);
        assert_eq!(Mode::choose(19 * 1024 - 1, false, &configs), Mode::Thin);
        let (low, _, _) = parse(&["--pgo", "--low-memory", "--train", "shell.qml"]).unwrap();
        assert!(low);
        assert_eq!(Mode::choose(32 * 1024, low, &configs), Mode::Thin);
        for mode in [Mode::Fat, Mode::Thin] {
            let path = profile_path(Path::new("folder"), b"counts", None, mode);
            let (_, _, replay) = parse(&["--pgo", "--use-profile", path.to_str().unwrap()]).unwrap();
            assert_eq!(Mode::choose(32 * 1024, false, &replay), mode);
        }
        assert!(parse(&["--pgo", "--low-memory", "--low-memory"]).is_err());
    }

    #[test]
    fn missing_tool_names_the_component() {
        let error = profdata(Path::new("missing/toolchain/lib")).unwrap_err();
        assert!(error.contains("llvm-profdata"));
        assert!(error.contains("rustup component add llvm-tools"));
    }
}
