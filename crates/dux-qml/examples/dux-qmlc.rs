//! Checks, dumps and times QML files.
//!
//! ```text
//! dux-qmlc check PATH...   reports the errors of files, and of all .qml and .js files in directories
//! dux-qmlc dump FILE       prints the unit
//! dux-qmlc decode [--copy] PATH...   measures decoding with all units and their JavaScript live
//! dux-qmlc time PATH...    compiles everything several times on one thread, then loads it from a cache
//! With --features profile-qml, time also measures encoding and decoding separately from filesystem work.
//! dux-qmlc precompile CACHE DIR...   fills a cache with the units of directories, by absolute path
//! ```

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use dux_qml::unit::Bound;
use dux_qml::{cache, compile, load, load_all};

fn collect(path: &Path, files: &mut Vec<PathBuf>, failed: &mut dyn FnMut(&Path, std::io::Error)) {
    if !path.is_dir() {
        files.push(path.to_owned());
        return;
    }
    let mut entries: Vec<_> = match std::fs::read_dir(path).and_then(Iterator::collect) {
        Ok(entries) => entries,
        Err(e) => return failed(path, e),
    };
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        let wanted = path.extension().is_some_and(|e| e == "qml" || e == "js");
        let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
        if (is_dir && !entry.file_name().to_string_lossy().starts_with('.')) || (!is_dir && wanted) {
            collect(&path, files, failed);
        }
    }
}

/// The files that can be read, and whether that is all of them.
fn read(paths: &[String]) -> (Vec<(String, String)>, bool) {
    let mut complete = true;
    let mut failed = |path: &Path, e: std::io::Error| {
        eprintln!("{}: {e}", path.display());
        complete = false;
    };
    let mut files = Vec::new();
    for path in paths.iter().map(Path::new) {
        collect(path, &mut files, &mut failed);
    }
    let mut read = Vec::new();
    for path in files {
        match std::fs::read_to_string(&path) {
            Ok(text) => read.push((path.to_string_lossy().into_owned(), text)),
            Err(e) => failed(&path, e),
        }
    }
    (read, complete)
}

fn exit(success: bool) -> ExitCode {
    if success { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

fn check(paths: &[String]) -> ExitCode {
    let (files, complete) = read(paths);
    let (mut failed, mut functions, mut native, mut literals) = (0, 0, 0, 0);
    for (path, source) in &files {
        match compile(path, source) {
            Ok(unit) => {
                if let Err(e) = psychoscript::CompiledFunctions::from_bytes(&unit.code()) {
                    println!("{path}: its functions can't be read: {e}");
                    failed += 1;
                }
                let unit = unit.tree().expect("a unit can be read");
                let bindings = unit.functions.iter().filter(|f| f.kind == dux_qml::unit::FunctionKind::Binding);
                functions += bindings.clone().count();
                native += bindings.filter(|f| f.native.is_some()).count();
                let literal = |b: &&dux_qml::unit::Binding| {
                    !matches!(
                        b.value,
                        Bound::Script(_)
                            | Bound::Handler(_)
                            | Bound::Object(_)
                            | Bound::List(_)
                            | Bound::Group(_)
                            | Bound::On(_)
                    )
                };
                literals += unit.objects.iter().flat_map(|o| &o.bindings).filter(literal).count();
            }
            Err(errors) => {
                failed += 1;
                errors.iter().for_each(|e| println!("{e}"));
            }
        }
    }
    println!(
        "{} files, {failed} with errors; {literals} literal bindings, {functions} with a function, {native} of them native",
        files.len()
    );
    exit(complete && failed == 0)
}

fn decode(paths: &[String]) -> ExitCode {
    use psychoscript::CompiledFunctions;
    let copy = paths[0] == "--copy";
    let (files, complete) = read(&paths[usize::from(copy)..]);
    let units: Vec<_> = files.iter().filter_map(|(path, source)| compile(path, source).ok()).collect();
    let rss = || {
        std::fs::read_to_string("/proc/self/status")
            .ok()?
            .lines()
            .find_map(|s| s.strip_prefix("VmRSS:")?.split_whitespace().next()?.parse::<usize>().ok())
    };
    let before = rss();
    let start = Instant::now();
    let sets: Vec<_> = units
        .iter()
        .map(|unit| {
            if copy {
                CompiledFunctions::from_bytes(&unit.code())
            } else {
                CompiledFunctions::from_shared_bytes(&unit.code())
            }
            .expect("fresh bytecode")
        })
        .collect();
    let elapsed = start.elapsed();
    let after = rss();
    println!("decode {} units: {elapsed:.2?}", sets.len());
    if let Some((a, b)) = before.zip(after) {
        println!("{} RSS bytes for decoded functions", b.saturating_sub(a) * 1024);
    }
    std::hint::black_box((&sets, &units));
    exit(complete && units.len() == files.len())
}

fn time(paths: &[String]) -> ExitCode {
    let (files, complete) = read(paths);
    let bytes: usize = files.iter().map(|(_, s)| s.len()).sum();
    let mut runs: Vec<Duration> = (0..10)
        .map(|_| {
            let start = Instant::now();
            for (path, source) in &files {
                _ = std::hint::black_box(compile(path, source));
            }
            start.elapsed()
        })
        .collect();
    let first = runs[0];
    runs.sort_unstable();
    println!(
        "{} files, {} KB: first {first:.1?}, median {:.1?}, best {:.1?}",
        files.len(),
        bytes / 1024,
        runs[runs.len() / 2],
        runs[0]
    );
    exit(time_cache(&files, bytes) && complete)
}

fn time_cache(files: &[(String, String)], bytes: usize) -> bool {
    let dir = std::env::temp_dir().join(format!("dux-qmlc-{}", std::process::id()));
    let paths: Vec<(&str, &str)> = files.iter().map(|(path, _)| (&**path, &**path)).collect();
    let start = Instant::now();
    load_all(&paths, &dir);
    println!("compiled on threads and written in {:.1?}", start.elapsed());
    let size: u64 = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.metadata().unwrap().len()).sum();
    println!("cache of {} KB, {:.1} times the sources", size / 1024, size as f64 / bytes as f64);

    let median = |what: &str, run: &dyn Fn() -> Vec<cache::Loaded>| {
        let mut runs = Vec::new();
        for _ in 0..20 {
            let start = Instant::now();
            let units = run();
            runs.push(start.elapsed());
            drop(units);
        }
        runs.sort_unstable();
        let per = runs[10] / files.len().max(1) as u32;
        println!("{what}: median {:.2?}, {per:.1?} each, worst {:.2?}", runs[10], runs[19]);
    };
    median("load, sources at hand", &|| files.iter().map(|(url, source)| load(url, source, &dir)).collect());
    median("load, one thread, with reading the sources", &|| {
        let load = |path: &str| load(path, &std::fs::read_to_string(path).unwrap(), &dir);
        files.iter().map(|(path, _)| load(path)).collect()
    });
    median("load_all", &|| load_all(&paths, &dir));

    let units = load_all(&paths, &dir);
    let same = |((url, source), unit): (&(String, String), &cache::Loaded)| {
        unit.as_ref().map(|u| (**u).clone()) == compile(url, source).as_ref().cloned()
    };
    assert!(files.iter().zip(&units).all(same), "the cache changed a unit");
    let start = Instant::now();
    let read = units.iter().flatten().filter(|u| u.tree().is_some()).count();
    println!("all of {read} units read in {:.2?}", start.elapsed());
    let start = Instant::now();
    let decoded = units
        .iter()
        .flatten()
        .filter(|u| psychoscript::CompiledFunctions::from_shared_bytes(&u.code()).is_ok())
        .count();
    println!("bytecode of {decoded} units decoded by PsychoScript in {:.2?}", start.elapsed());
    match std::fs::remove_dir_all(&dir) {
        Ok(()) => true,
        Err(e) => {
            eprintln!("{}: {e}", dir.display());
            false
        }
    }
}

fn precompile(cache_dir: &Path, dirs: &[String]) -> ExitCode {
    let mut failed = false;
    for dir in dirs {
        let start = Instant::now();
        let files = std::fs::canonicalize(dir)
            .and_then(|dir| cache::load_dir(&dir, |path| path.to_string_lossy().into_owned(), cache_dir));
        match files {
            Ok(files) => {
                let errors = files.iter().filter_map(|(_, loaded)| loaded.as_ref().err());
                println!(
                    "{dir}: {} files, {} with errors, {:.1?}",
                    files.len(),
                    errors.clone().count(),
                    start.elapsed()
                );
                errors.flatten().for_each(|e| println!("{e}"));
                failed |= files.iter().any(|(_, loaded)| loaded.is_err());
            }
            Err(e) => {
                eprintln!("{dir}: {e}");
                failed = true;
            }
        }
    }
    exit(!failed)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.split_first().map(|(command, rest)| (command.as_str(), rest)) {
        Some(("check", paths)) if !paths.is_empty() => check(paths),
        Some(("decode", paths)) if !paths.is_empty() => decode(paths),
        Some(("time", paths)) if !paths.is_empty() => time(paths),
        Some(("precompile", [cache_dir, dirs @ ..])) if !dirs.is_empty() => precompile(Path::new(cache_dir), dirs),
        Some(("dump", [path])) => match std::fs::read_to_string(path) {
            Ok(source) => match compile(path, &source) {
                Ok(unit) => {
                    println!("{unit:#?}");
                    ExitCode::SUCCESS
                }
                Err(errors) => {
                    errors.iter().for_each(|e| eprintln!("{e}"));
                    ExitCode::FAILURE
                }
            },
            Err(e) => {
                eprintln!("{path}: {e}");
                ExitCode::FAILURE
            }
        },
        _ => {
            eprintln!(
                "usage: dux-qmlc check PATH... | dump FILE | decode [--copy] PATH... | time PATH... | precompile CACHE DIR..."
            );
            ExitCode::from(2)
        }
    }
}
