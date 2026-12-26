//! Arrange the code by when a program runs it, so that what it uses fills few pages of memory.
//! Only the final fat PGO link has the complete set of native symbols.
use std::collections::HashMap;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::tools::{Result, output};

/// The runs of tests/perf/order/Order.qml. The first fills the caches and opens everything.
pub const RUNS: [&str; 6] = ["open", "start", "open", "idle", "scroll", "scroll-more"];
/// The last run scrolls 480 frames more than the one before. What an eighth of them runs is a frame's.
const FRAMES: u64 = 480 / 8;
/// Training has no display. What talks to one is kept together, after what surely runs.
const DISPLAY: [&str; 6] = [
    "rune_wayland::",
    "dux_rune::wayland::",
    "rune_dbus::",
    "rune_a11y::",
    "dux_services::dbus::",
    "dux_services::status_item::",
];

/// When a program needs a function, in the order of the groups in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Use {
    Frame,
    Start,
    Opening,
    Idle,
    /// Compiled without counters, as all of the standard library is.
    Uncounted,
    Display,
    /// Reached only without caches, or by the training of the optimizer.
    Corner,
}

const USES: [(&str, Use); 5] = [
    ("frame", Use::Frame),
    ("start", Use::Start),
    ("open", Use::Opening),
    ("idle", Use::Idle),
    ("corner", Use::Corner),
];

fn key(name: &str) -> String {
    // The training executable and final library have different crate hashes. LLVM adds suffixes to its copies.
    format!("{:#}", rustc_demangle::demangle(name.split('.').next().unwrap_or(name)))
}

/// How often the busiest block of each function ran.
fn counts(profile: &str) -> HashMap<String, u64> {
    let mut functions = HashMap::new();
    let mut current = None;
    for line in profile.lines() {
        if let Some(header) = line.strip_suffix(':') {
            current = header.trim().rsplit(';').next().filter(|s| s.starts_with("_R"));
        } else if let Some(blocks) = line.trim().strip_prefix("Block counts: [")
            && let Some(name) = current.take()
        {
            let most = blocks.trim_end_matches(']').split(", ").filter_map(|n| n.parse().ok()).max().unwrap_or(0);
            let count = functions.entry(key(name)).or_insert(0);
            *count = most.max(*count);
        }
    }
    functions
}

/// A line for each function the runs reached: its use and its name.
fn uses(runs: &[HashMap<String, u64>]) -> String {
    let [cold, start, open, idle, scroll, more] = runs else { panic!("expected a profile of each run") };
    let ran = |run: &HashMap<String, u64>, name: &str| run.get(name).copied().unwrap_or(0);
    let mut lines: Vec<String> = more
        .keys()
        .filter_map(|name| {
            let place = if ran(more, name) >= ran(scroll, name) + FRAMES {
                "frame"
            } else if ran(start, name) > 0 {
                "start"
            } else if ran(open, name) + ran(more, name) > 0 {
                "open"
            } else if ran(idle, name) > 0 {
                "idle"
            } else if ran(cold, name) > 0 {
                "corner"
            } else {
                return None;
            };
            Some(format!("{place} {name}\n"))
        })
        .collect();
    lines.sort_unstable();
    lines.concat()
}

/// Sorts the profiles of `RUNS` into uses.
pub fn sort(tool: &Path, profiles: &[PathBuf]) -> Result<String> {
    let runs = profiles.iter().map(|p| Ok(counts(&show(tool, p)?))).collect::<Result<Vec<_>>>()?;
    Ok(uses(&runs))
}

fn show(tool: &Path, profile: &Path) -> Result<String> {
    output(Command::new(tool).args(["show", "--all-functions", "--counts"]).arg(profile))
}

/// The symbols by use. Within one, callers and what they call most are neighbors, then LLVM's order.
fn order(uses: &str, profile: &HashMap<String, u64>, called: &str, symbols: &str) -> String {
    let uses: HashMap<&str, Use> = uses
        .lines()
        .filter_map(|line| {
            let (place, name) = line.split_once(' ')?;
            Some((name, USES.iter().find(|(name, _)| *name == place)?.1))
        })
        .collect();
    let place = |name: &str| {
        let name = key(name);
        match (uses.get(name.as_str()), profile.get(&name)) {
            (Some(place), _) => Some(*place),
            (None, Some(1..)) => Some(Use::Corner),
            _ if DISPLAY.iter().any(|part| name.contains(part)) => Some(Use::Display),
            (None, Some(0)) => None,
            (None, None) => Some(Use::Uncounted),
        }
    };
    let called: HashMap<&str, usize> = called.lines().enumerate().map(|(i, name)| (name, i)).collect();
    let mut list: Vec<(Use, usize, &str)> = symbols
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let name = matches!(fields.nth(1), Some("t" | "T")).then(|| fields.next())??;
            let place = name.starts_with("_R").then(|| place(name))??;
            Some((place, called.get(name).copied().unwrap_or(usize::MAX), name))
        })
        .collect();
    list.sort_by_key(|(place, call, _)| (*place, *call));
    list.iter().flat_map(|(_, _, name)| [name, "\n"]).collect()
}

/// LLD sorts by the profile's calls only without a list. So link once to hear its order.
fn calls(args: &[OsString], object: &Path) -> Result<String> {
    let (list, program) = (object.with_extension("calls"), object.with_extension("unordered"));
    let mut args = args.to_vec();
    let at = args.iter().position(|a| a == "-o").ok_or("Expected the output of the link after -o")?;
    *args.get_mut(at + 1).ok_or("Expected a file after -o")? = program.clone().into();
    let mut file = OsString::from("--print-symbol-order=");
    file.push(&list);
    let sorted = "-Wl,--call-graph-profile-sort=hfsort";
    output(Command::new("cc").args(args).arg(sorted).arg("-Xlinker").arg(file))?;
    let _ = fs::remove_file(program);
    // LLD writes no file when the objects carry no calls.
    Ok(fs::read_to_string(list).unwrap_or_default())
}

pub fn link(profile: OsString) -> Result {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let tools = env::var_os("DUX_PGO_TOOLS").ok_or("Missing llvm-tools directory")?;
    let (tools, profile) = (Path::new(&tools), Path::new(&profile));
    let objects: Vec<_> = args.iter().filter(|a| a.as_encoded_bytes().ends_with(b".rcgu.o")).collect();
    let Some(object) = objects.first().map(Path::new) else {
        return Err("Expected a native Rust object for the fat PGO link".into());
    };
    let uses = fs::read_to_string(profile.with_extension("order")).map_err(|e| e.to_string())?;
    let counts = counts(&show(&tools.join("llvm-profdata"), profile)?);
    let symbols = output(Command::new(tools.join("llvm-nm")).args(["--no-sort", "--defined-only"]).args(&objects))?;
    // Keep the list beside rustc's temporary objects. No absolute paths in the output.
    let path = object.with_extension("order");
    fs::write(&path, order(&uses, &counts, &calls(&args, object)?, &symbols)).map_err(|e| e.to_string())?;
    let mut file = OsString::from("--symbol-ordering-file=");
    file.push(path);
    let err = Command::new("cc").args(args).arg("-Xlinker").arg(file).arg("-Wl,--no-warn-symbol-ordering").exec();
    Err(format!("Cannot run linker: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(functions: &[(&str, u64)]) -> HashMap<String, u64> {
        functions.iter().map(|(name, count)| (format!("foo::{name}"), *count)).collect()
    }

    #[test]
    fn a_function_counts_as_often_as_its_busiest_block() {
        let profile = "  unit;_RNvCsa_3foo3one:\n    Counters: 2\n    Block counts: [0, 10]\n  _RNvCsa_3foo3two:\n    Block counts: [0]\n  _RNvCsb_3foo3one:\n    Block counts: [3]\n  main:\n    Block counts: [1]";
        assert_eq!(counts(profile), run(&[("one", 10), ("two", 0)]));
    }

    #[test]
    fn the_first_use_of_a_function_places_it() {
        let runs = [
            run(&[("cold", 9), ("one", 1)]),
            run(&[("one", 1), ("row", 20)]),
            run(&[("one", 2), ("two", 1), ("row", 50)]),
            run(&[("one", 2), ("two", 1), ("tidy", 700)]),
            run(&[("one", 1), ("row", 260)]),
            run(&[("one", 30), ("row", 740), ("cold", 0), ("two", 0), ("tidy", 0)]),
        ];
        assert_eq!(uses(&runs), "corner foo::cold\nframe foo::row\nidle foo::tidy\nopen foo::two\nstart foo::one\n");
    }

    #[test]
    fn groups_follow_each_other_and_calls_order_each() {
        let uses = "frame foo::row\nstart foo::one\nstart foo::six\nstart foo::two\n";
        let profile = run(&[("row", 9), ("one", 1), ("six", 1), ("two", 1), ("cold", 4), ("never", 0)]);
        let symbols = "0 t _RNvCsb_3foo4cold\n0 t _RNvCsb_3foo5never\n0 t _RNvCsb_3foo3two\n0 r _RNvCsb_3foo3one\n0 T _RNvCsb_3foo3one.llvm.42\n0 t _RNvCsb_3foo3six\n0 t _RNvCsb_3foo3row\n0 t _RNvCsb_4core3fmt\n0 t _RNvCsb_12rune_wayland4bind\n0 T main";
        let called = "$x\n_RNvCsb_3foo3row\n_RNvCsb_3foo3six\n_RNvCsb_3foo3one.llvm.42\n";
        assert_eq!(
            order(uses, &profile, called, symbols),
            "_RNvCsb_3foo3row\n_RNvCsb_3foo3six\n_RNvCsb_3foo3one.llvm.42\n_RNvCsb_3foo3two\n_RNvCsb_4core3fmt\n_RNvCsb_12rune_wayland4bind\n_RNvCsb_3foo4cold\n"
        );
    }

    #[test]
    fn the_runs_are_those_of_the_config() {
        let config = fs::read_to_string(crate::tools::root().join("tests/perf/order/Order.qml")).unwrap();
        for run in RUNS {
            assert!(config.contains(&format!("\"{run}\"")), "{run}");
        }
    }
}
