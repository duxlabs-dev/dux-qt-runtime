//! Runs quickshell configs: the command line, finding and compiling the documents, the event loop, and reloading.

#[cfg(feature = "native")]
extern crate self as dux_qt_runtime;

mod ahead;
mod app;
mod capi;
#[cfg(feature = "census")]
mod census;
#[cfg(feature = "delegate-profile")]
mod delegate_profile;
mod documents;
mod embedding;
#[cfg(all(feature = "scroll-replay", target_os = "linux"))]
#[path = "../../../tests/perf/scroll/replay.rs"]
pub mod replay;

pub use documents::url_of;
pub use embedding::App;
mod generation;
mod hands;
#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod heap;
mod hints;
mod known;
#[cfg(feature = "native")]
pub mod native;
mod preprocess;
mod qmltest;
mod rest;
mod sandboxed;
mod watch;

use dux_services::cli::{Outcome, Program};
use dux_services::debuginfo::BuildInfo;

/// The CLI and the instrumented build of this crate use the same entry point.
pub fn main() {
    std::process::exit(run(&own_arguments()));
}

fn own_arguments() -> Vec<String> {
    std::env::args_os().map(|a| a.to_string_lossy().into_owned()).collect()
}

/// Does what a command line says, on the main thread. The first argument is the name of the program.
pub fn run(arguments: &[String]) -> i32 {
    App::new().run_args(arguments)
}

/// Says what this machine draws with, for people who are about to use the library.
fn check() -> i32 {
    match dux_rune::Offscreen::default().card() {
        Ok(card) => {
            println!("Draws with {card}{}", hint(&card));
            0
        }
        Err(e) => {
            eprintln!("Cannot draw: {e}");
            1
        }
    }
}

fn hint(card: &str) -> &'static str {
    if !card.contains("llvmpipe") {
        return "";
    }
    "\nThat is the processor, which is slow. Install the Vulkan driver of your graphics card if you have one."
}

fn launch(app: App, arguments: &[String]) -> i32 {
    #[cfg(feature = "multimedia")]
    if dux_multimedia::helped() {
        return 0;
    }
    // The one above is a program this one runs, which also has to have the same arguments.
    #[cfg(target_os = "linux")]
    if sandboxed::is_meant(arguments) {
        return sandboxed::run(app, arguments);
    }
    if arguments.get(1).is_some_and(|s| s == "--check") {
        return check();
    }
    if arguments.get(1).is_some_and(|s| s == "--compile") {
        use documents::package::Check;
        let (mode, args) = match &arguments[2..] {
            [flag, rest @ ..] if flag == "--strict" => (Check::Strict, rest),
            [flag, rest @ ..] if flag == "--verbose" => (Check::Verbose, rest),
            args => (Check::Root, args),
        };
        let (config, dir) = match args {
            [config, flag, dir] if flag == "-o" && !config.is_empty() && !dir.is_empty() => (config, dir),
            _ => {
                eprintln!("usage: dux-qt-runtime --compile [--verbose | --strict] <config> -o <folder>");
                return 2;
            }
        };
        return match documents::package::build(config.as_ref(), dir.as_ref(), mode) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("Compiling {config}: {e}");
                1
            }
        };
    }
    if let Some(arguments) = qmltest::is_meant(arguments) {
        return qmltest::run(arguments, app);
    }
    let build = BuildInfo { revision: env!("DUX_GIT_REVISION").to_owned(), ..BuildInfo::default() };
    let program = Program::current(build);
    let env = program.env.clone();
    match program.run(arguments) {
        Outcome::Exit(code) => code,
        Outcome::Launch(request) => app::launch(request, &env, app),
        // There are no windows on Linux yet to tell the user in. The restarted config logs where the report is.
        #[cfg(target_os = "linux")]
        Outcome::Crashed(_) => 0,
        Outcome::Tooling(request) => {
            // The files describe Qt's modules to Qt's tools, and there are neither here.
            request.logger.bare(dux_services::log::Level::Critical, "This runtime has no tooling support yet.");
            -1
        }
    }
}
