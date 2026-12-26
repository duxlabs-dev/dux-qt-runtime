//! Finding and running the tools.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Instant;

pub type Result<T = ()> = std::result::Result<T, String>;

/// The nightly of Miri, the sanitizers and the fuzzer. The product is built with rust-toolchain.toml's.
pub const NIGHTLY: &str = "nightly-2026-12-25";

pub fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("xtask is in the workspace")
}

pub fn output(command: &mut Command) -> Result<String> {
    let run = command.output().map_err(|e| format!("{}: {e}", command.get_program().to_string_lossy()))?;
    if !run.status.success() {
        return Err(String::from_utf8_lossy(&run.stderr).into_owned());
    }
    String::from_utf8(run.stdout).map_err(|e| e.to_string())
}

pub fn rustc(args: &[&str]) -> Result<String> {
    Ok(output(Command::new("rustc").args(args).current_dir(root()))?.trim().to_owned())
}

pub fn host() -> Result<String> {
    rustc(&["--print", "host-tuple"])
}

/// What may run at once: the machines are shared.
pub fn jobs() -> Result<usize> {
    let most = if cfg!(target_os = "macos") { 5 } else { 6 };
    let jobs = match std::env::var("DUX_JOBS") {
        Ok(jobs) => jobs.parse().map_err(|_| format!("DUX_JOBS isn't a number: {jobs}"))?,
        Err(_) => jobs_within(free_memory(), most),
    };
    Ok(jobs.max(1))
}

const JOB_MEMORY: u64 = 2 << 30;

fn jobs_within(free: Option<u64>, most: usize) -> usize {
    let Some(free) = free else { return most };
    usize::try_from(free / JOB_MEMORY).unwrap_or(most).clamp(1, most)
}

/// In bytes, with what the system would give up for a program that asks.
pub fn free_memory() -> Option<u64> {
    if cfg!(target_os = "linux") {
        return available_in_meminfo(&std::fs::read_to_string("/proc/meminfo").ok()?);
    }
    if cfg!(target_os = "macos") {
        let output = Command::new("vm_stat").output().ok()?;
        return available_in_vm_stat(&String::from_utf8_lossy(&output.stdout));
    }
    None
}

fn available_in_meminfo(text: &str) -> Option<u64> {
    let line = text.lines().find_map(|line| line.strip_prefix("MemAvailable:"))?;
    Some(line.trim().strip_suffix(" kB")?.parse::<u64>().ok()? << 10)
}

fn available_in_vm_stat(text: &str) -> Option<u64> {
    let page: u64 = text.split_once("page size of ")?.1.split_once(' ')?.0.parse().ok()?;
    let pages = |name: &str| {
        let line = text.lines().find_map(|line| line.strip_prefix(name))?;
        line.trim().trim_end_matches('.').parse::<u64>().ok()
    };
    Some((pages("Pages free:")? + pages("Pages inactive:")? + pages("Pages speculative:")?) * page)
}

/// A tool as `cargo <name>`, and what installs it.
#[derive(Clone, Copy)]
pub struct Tool(pub &'static str, pub &'static str);

pub const NEXTEST: Tool = Tool("nextest", "cargo install --locked cargo-nextest");
pub const DENY: Tool = Tool("deny", "cargo install --locked cargo-deny");
pub const MACHETE: Tool = Tool("machete", "cargo install --locked cargo-machete");
pub const FUZZ: Tool = Tool("fuzz", "cargo install --locked cargo-fuzz");
pub const LLVM_COV: Tool = Tool("llvm-cov", "cargo install --locked cargo-llvm-cov");

/// Fails with everything that is missing at once.
pub fn need(tools: &[Tool]) -> Result {
    let missing: Vec<String> = tools.iter().filter(|tool| !tool.is_here()).map(Tool::how_to_get).collect();
    if missing.is_empty() { Ok(()) } else { Err(missing.join("\n")) }
}

impl Tool {
    pub fn is_here(&self) -> bool {
        answers(without_ours(&mut Command::new("cargo")).args([self.0, "--version"]))
    }

    pub fn how_to_get(&self) -> String {
        format!("cargo-{} is missing. Install it with\n  {}", self.0, self.1)
    }
}

pub fn need_nightly() -> Result {
    let sysroot = Command::new("rustc").arg(format!("+{NIGHTLY}")).args(["--print", "sysroot"]).output();
    let sysroot = sysroot.ok().filter(|o| o.status.success());
    let sysroot = sysroot.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned());
    let complete = sysroot.is_some_and(|sysroot| {
        let sysroot = Path::new(&sysroot);
        sysroot.join("lib/rustlib/src/rust/library/Cargo.lock").exists()
            && sysroot.join("bin").join(format!("cargo-miri{}", std::env::consts::EXE_SUFFIX)).exists()
    });
    if complete {
        return Ok(());
    }
    Err(format!(
        "{NIGHTLY} with Miri and the standard library's source is missing. Install it with\n  \
         rustup toolchain install {NIGHTLY} --profile minimal -c miri -c rust-src -c llvm-tools"
    ))
}

pub fn need_target(target: &str) -> Result {
    // From the workspace, for the toolchain it names.
    let mut rustc = Command::new("rustc");
    let output = without_ours(&mut rustc).args(["--print", "target-libdir", "--target", target]).current_dir(root());
    let installed = output.output().is_ok_and(|o| Path::new(String::from_utf8_lossy(&o.stdout).trim()).is_dir());
    if installed { Ok(()) } else { Err(format!("{target} is missing. Install it with\n  rustup target add {target}")) }
}

fn answers(command: &mut Command) -> bool {
    command.stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// `cargo` in the workspace, at a low priority.
pub fn cargo<'a>(arguments: impl IntoIterator<Item = &'a str>) -> Result<Command> {
    let mut command = if cfg!(unix) {
        let mut nice = Command::new("nice");
        nice.args(["-n", "10", "cargo"]);
        nice
    } else {
        Command::new("cargo")
    };
    command.args(arguments).current_dir(root()).env("CARGO_BUILD_JOBS", jobs()?.to_string());
    without_ours(&mut command);
    Ok(command)
}

/// Forgets what the cargo that runs this set for it: the toolchain, and the package, which cargo-machete looks at.
fn without_ours(command: &mut Command) -> &mut Command {
    for (name, _) in std::env::vars_os() {
        let told = name.to_string_lossy();
        let package = ["CARGO_PKG_", "CARGO_MANIFEST_"].iter().any(|prefix| told.starts_with(prefix));
        if package || matches!(&*told, "CARGO" | "RUSTC" | "RUSTDOC" | "RUSTUP_TOOLCHAIN") {
            command.env_remove(&name);
        }
    }
    command
}

/// `cargo` of the pinned nightly. It builds in a directory of its own, to leave the usual one warm.
pub fn nightly<'a>(name: &str, arguments: impl IntoIterator<Item = &'a str>) -> Result<Command> {
    let mut command = cargo(arguments)?;
    command.env("RUSTUP_TOOLCHAIN", NIGHTLY).env("CARGO_TARGET_DIR", root().join("target").join(name));
    Ok(command)
}

pub fn step(name: &str, command: &mut Command) -> Result {
    eprintln!("\n== {name}");
    let start = Instant::now();
    let status = command.status().map_err(|e| format!("{name}: {e}"))?;
    if !status.success() {
        return Err(format!("{name} failed."));
    }
    eprintln!("== {name}: {:.1?}", start.elapsed());
    Ok(())
}

/// Runs steps that take one thread each at the same time, as far as the jobs allow.
pub fn steps_at_once(mut steps: Vec<(&str, Command)>) -> Result<Vec<Result>> {
    let mut results = Vec::new();
    for steps in steps.chunks_mut(jobs()?) {
        results.extend(std::thread::scope(|scope| {
            let running: Vec<_> =
                steps.iter_mut().map(|(name, command)| scope.spawn(|| quiet_step(name, command))).collect();
            running.into_iter().map(|step| step.join().expect("a step")).collect::<Vec<_>>()
        }));
    }
    Ok(results)
}

/// Runs steps one after another, with their output in `target/log`, and shows the end of what failed.
pub fn steps_to_logs(steps: Vec<(&str, Command)>) -> Vec<Result> {
    steps.into_iter().map(|(name, mut command)| step_to_log(name, &mut command)).collect()
}

fn step_to_log(name: &str, command: &mut Command) -> Result {
    const SHOWN: usize = 40;
    let path = root().join("target/log").join(format!("{}.log", name.replace(' ', "-")));
    let told = |e: std::io::Error| format!("{name}: {e}");
    std::fs::create_dir_all(root().join("target/log")).map_err(told)?;
    let log = std::fs::File::create(&path).map_err(told)?;
    let start = Instant::now();
    let status = command.stdout(log.try_clone().map_err(told)?).stderr(log).status().map_err(told)?;
    if status.success() {
        eprintln!("== {name}: {:.1?}", start.elapsed());
        return Ok(());
    }
    let text = std::fs::read(&path).map_err(told)?;
    let text = String::from_utf8_lossy(&text);
    let lines: Vec<&str> = text.lines().collect();
    let end = lines[lines.len().saturating_sub(SHOWN)..].join("\n");
    eprintln!("\n== {name} FAILED after {:.1?}\n{end}", start.elapsed());
    Err(format!("{name} failed: {}", path.display()))
}

/// Shows the output at the end, in one piece.
fn quiet_step(name: &str, command: &mut Command) -> Result {
    let start = Instant::now();
    let output = command.output().map_err(|e| format!("{name}: {e}"))?;
    let (out, err) = (String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    eprintln!("\n== {name}\n{out}{err}== {name}: {:.1?}", start.elapsed());
    if output.status.success() { Ok(()) } else { Err(format!("{name} failed.")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_gigabytes_for_each_job() {
        let gigabytes = |n: u64| Some(n << 30);
        for (free, jobs) in [(0, 1), (1, 1), (3, 1), (4, 2), (5, 2), (11, 5), (12, 6), (64, 6)] {
            assert_eq!(jobs_within(gigabytes(free), 6), jobs, "{free} GB");
        }
        assert_eq!(jobs_within(gigabytes(64), 5), 5);
        assert_eq!(jobs_within(None, 5), 5);
    }

    #[test]
    fn reads_what_the_systems_say() {
        let linux = "MemTotal:       31900000 kB\nMemFree:         1139304 kB\nMemAvailable:   12885996 kB\n";
        assert_eq!(available_in_meminfo(linux), Some(12885996 << 10));
        assert_eq!(available_in_meminfo("MemTotal: 1 kB"), None);
        let mac = "Mach Virtual Memory Statistics: (page size of 16384 bytes)\n\
                   Pages free:                                    95567.\n\
                   Pages active:                                 211660.\n\
                   Pages inactive:                               206964.\n\
                   Pages speculative:                              4092.\n";
        assert_eq!(available_in_vm_stat(mac), Some((95567 + 206964 + 4092) * 16384));
        assert_eq!(available_in_vm_stat(""), None);
    }
}
