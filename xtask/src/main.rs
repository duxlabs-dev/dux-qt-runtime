//! The checks, by one command each. docs/CHECKS.md says what they cover.

mod archive;
mod bundle;
mod checks;
mod install;
mod memory;
mod notices;
#[cfg(unix)]
mod order;
mod release;
mod sweep;
mod tools;

use std::process::ExitCode;
use std::time::Instant;

use tools::Result;

const USAGE: &str = "\
cargo xtask <command>

  notices <folder>          collect runtime licences for this platform
  install --prefix <folder> [--pgo] [--pack-relocations] [--compile <config> -o <folder>]   install the Linux runtime side by side
  release --pgo [--low-memory | --order-code] [--pack-relocations] [--train <config> ... | --use-profile <file>]   build the distribution
  archive <folder> [--pgo]  what testers unpack, built in a container against glibc 2.36
  bundle --app <checkout> [--release | --profile dist] [--out <folder>] [--trial <folder>] [--runtime <library>]
                            a Dux app as a macOS app
  check                     formatting, clippy, tests, dependencies: before every push
  merged                    check, conformance, native, release and the other systems, side by side: for each new main
  sweep                     old builds in target, which check and merged remove too
  conformance               the cases recorded from Qt
  programs [seed [count]]   generated QML on native expressions, the VM and Qt 6.12.1
  rows [seed [count]]       the same with views whose rows come and go
  nightly                   2048 of each of these two that no night had before
  miri [stacked|tree]       undefined behaviour in what runs without FFI
  sanitize [address|thread] memory errors, leaks and data races in what Miri can't run
  fuzz [target] [seconds]   random input, 60 seconds each unless told otherwise
  coverage                  which lines the tests reach
  all                       check, conformance, the other systems, fuzz, sanitize and miri

DUX_JOBS says how much runs at once, instead of what the free memory allows.
DUX_MIRI_SLICE is the part of the slow tests Miri runs, as 2/40. 1/1 is all.";

fn run(arguments: &[&str]) -> Result {
    match arguments {
        ["notices", folder] => notices::write(std::path::Path::new(folder)),
        ["install", args @ ..] => install::run(args),
        ["release", args @ ..] => release::run(args),
        ["archive", args @ ..] => archive::run(args),
        ["bundle", args @ ..] => bundle::run(args),
        ["check"] => checks::check(),
        ["merged"] => checks::merged(),
        ["sweep"] => sweep::sweep(),
        ["conformance"] => checks::conformance(),
        ["programs", args @ ..] if args.len() <= 2 => checks::programs(args),
        ["nightly"] => checks::new_programs(),
        ["rows", args @ ..] if args.len() <= 2 => checks::rows(args),
        ["miri"] => checks::miri(None),
        ["miri", model] => checks::miri(Some(model)),
        ["sanitize"] => checks::sanitize(None),
        ["sanitize", sanitizer] => checks::sanitize(Some(sanitizer)),
        ["fuzz"] => checks::fuzz(None, checks::FUZZ_SECONDS),
        ["fuzz", target] => match target.parse() {
            Ok(seconds) => checks::fuzz(None, seconds),
            Err(_) => checks::fuzz(Some(target), checks::FUZZ_SECONDS),
        },
        ["fuzz", target, seconds] => {
            let seconds = seconds.parse().map_err(|_| format!("not a number of seconds: {seconds}"))?;
            checks::fuzz(Some(target), seconds)
        }
        ["coverage"] => checks::coverage(),
        ["all"] => checks::all(),
        _ => Err(USAGE.into()),
    }
}

fn main() -> ExitCode {
    #[cfg(unix)]
    if let Some(profile) = std::env::var_os("DUX_PGO_ORDER") {
        if let Err(message) = order::link(profile) {
            eprintln!("{message}");
        }
        return ExitCode::FAILURE;
    }
    #[cfg(unix)]
    if let Some(dir) = std::env::var_os("DUX_PGO_INSTRUMENT") {
        return release::instrument(dir, false);
    }
    #[cfg(target_os = "linux")]
    if let Some(dir) = std::env::var_os("DUX_NATIVE_PROFILE") {
        return release::instrument(dir, true);
    }
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let start = Instant::now();
    match run(&arguments) {
        Ok(()) => {
            eprintln!("\nPassed in {:.0?}.", start.elapsed());
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("\n{message}");
            ExitCode::FAILURE
        }
    }
}
