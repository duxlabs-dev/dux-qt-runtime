//! Generated programs print the same compiled, in the VM and on Qt. One that doesn't is made as small as possible.

use std::fmt::Write as _;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use dux_conformance::generate::{Choices, HELPERS, program, quiet_rows, rows, smaller};

/// How many programs one process runs.
const BATCH: usize = 24;
/// Begins the kind of a difference that a second run didn't show.
const ONCE: &str = "not repeatable, ";
/// How long one may take.
const LIMIT: Duration = Duration::from_secs(12);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Side {
    Compiled,
    Vm,
    Qt,
}

/// What makes a program of choices.
type Maker = fn(&mut Choices) -> String;

fn command(side: Side) -> Command {
    let mut command = match side {
        Side::Qt => {
            let mut c = Command::new(std::env::var_os("DUX_QT_PYTHON").unwrap_or_else(|| "python3".into()));
            c.arg(dux_conformance::root().join("record.py"));
            c
        }
        _ => Command::new(env!("CARGO_BIN_EXE_dux-conformance")),
    };
    match side {
        Side::Vm => command.env("DUX_CONFORMANCE_VM_ONLY", "1"),
        _ => command.env_remove("DUX_CONFORMANCE_VM_ONLY"),
    };
    command.arg("--each").env("TZ", "UTC").env("LC_ALL", "C.UTF-8");
    command
}

/// Runs the files, in further processes after one that crashes or hangs.
fn run(side: Side, files: &[PathBuf]) -> Vec<String> {
    let mut all = Vec::new();
    while all.len() < files.len() {
        let mut child = command(side)
            .args(&files[all.len()..])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap_or_else(|e| panic!("{side:?} doesn't start: {e}"));
        let mut out = child.stdout.take().unwrap();
        let (text, seen) = (Mutex::new(Vec::new()), Mutex::new(Instant::now()));
        std::thread::scope(|scope| {
            let reader = scope.spawn(|| {
                let mut buffer = [0; 1 << 16];
                while let Ok(n @ 1..) = out.read(&mut buffer) {
                    text.lock().unwrap().extend_from_slice(&buffer[..n]);
                    if buffer[..n].contains(&0x1e) {
                        *seen.lock().unwrap() = Instant::now();
                    }
                }
            });
            while !reader.is_finished() {
                // One that prints forever is as much of a fault.
                if seen.lock().unwrap().elapsed() > LIMIT || text.lock().unwrap().len() > 64 << 20 {
                    _ = child.kill();
                }
                std::thread::sleep(Duration::from_millis(3));
            }
        });
        _ = child.wait();
        let text = String::from_utf8_lossy(&text.into_inner().unwrap()).into_owned();
        let mut parts: Vec<_> = text.split("\u{1e}\n").map(|t| plain(t, files[0].parent().unwrap())).collect();
        let rest = parts.pop().unwrap_or_default();
        all.append(&mut parts);
        if all.len() < files.len() {
            all.push(format!("{rest}! ends here\n"));
        }
    }
    all
}

/// Without the numbers that Qt counts its types with.
fn plain(text: &str, dir: &Path) -> String {
    let text = text.replace(dir.to_str().unwrap(), "/programs");
    let mut out = String::new();
    let mut rest = &*text;
    while let Some(at) = ["_QMLTYPE_", "_QML_", "/Case"].iter().filter_map(|w| Some(rest.find(w)? + w.len())).min() {
        out.push_str(&rest[..at]);
        rest = rest[at..].trim_start_matches(|c: char| c.is_ascii_digit());
    }
    // Which one JavaScript has depends on what Qt's engine kept of a number. And once a module like QtQuick.Layouts is
    // loaded, warnings name an Item by its class.
    let same = [
        ("assign double to", "assign int to"),
        ("QVariant(double, ", "QVariant(int, "),
        ("QML QQuickItem*:", "QML Item:"),
        ("QML QQuickItem:", "QML Item:"),
        // What a list model gives for an object it holds.
        ("[object V4ReferenceObject]", "[object Object]"),
        // Fields of a font that are missing here, and where an error keeps its place.
        (r#",\"contextFontMerging\":false,\"preferTypoLineMetrics\":false"#, ""),
        (r#"["stack", "fileName", "lineNumber", "message"]"#, r#"["message", "stack"]"#),
        // Behind a `?.` a call is a read there.
        ("Cannot call method", "Cannot read property"),
        ("Cannot convert a symbol to a string.", "Cannot convert a symbol to a string"),
        // Which kind of list it was.
        ("assign QJSValue to", "assign QVariantList to"),
        ("assign QStringList to", "assign QVariantList to"),
        ("assign QList<int> to", "assign QVariantList to"),
        ("Value is undefined and could not be converted", "Object.getOwnPropertyNames cannot convert undefined"),
        // Half a character.
        ("\u{fffd}", ""),
        ("\\ud83d", ""),
        ("\\ude00", ""),
    ];
    let text = same.iter().fold(out + rest, |text, (from, to)| text.replace(from, to));
    let worded = |l: &str| {
        if l.contains("setParentItem: Parent") || l.contains("Can not move item under itself") {
            return "W an item under itself".to_owned();
        }
        if l.contains("Could not convert argument ") {
            return "W an argument that doesn't fit".to_owned();
        }
        // A key that isn't just a name.
        if let Some((start, rest)) = l.split_once("Cannot read property '")
            && let Some((key, of)) = rest.rsplit_once("' of ")
            && (key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
        {
            return format!("{start}Cannot read property of {of}");
        }
        // Qt says an address or nothing of some values.
        match l.split_once("Could not find any constructor for value type") {
            Some((_, l)) => format!("W no constructor for{}", l.split(" to call").next().unwrap_or_default()),
            None => l.to_owned(),
        }
    };
    let text: String = text.lines().map(|l| worded(l) + "\n").collect();
    // How often Qt says these depends on the order it takes notes in, and on when it lays out.
    let told = [
        "StretchFactor requires fill",
        "olish loop",
        "QColor::set",
        "expression for ",
        "Could not convert QVariant(",
        "olish() loop",
        "called polish() inside",
        "QFont::fromString",
        "Too many arguments, ignoring",
        "W @",
    ];
    let mut lines: Vec<&str> = text.lines().filter(|l| !l.is_empty() && !told.iter().any(|t| l.contains(t))).collect();
    let mut i = 2;
    while i + 1 < lines.len() {
        if lines[i].contains("Binding loop detected") && lines[i..i + 2] == lines[i - 2..i] {
            lines.drain(i..i + 2);
        } else {
            i += 1;
        }
    }
    lines.iter().map(|l| format!("{l}\n")).collect()
}

struct Work {
    dir: PathBuf,
    made: AtomicUsize,
    sides: &'static [Side],
    jobs: usize,
    make: Maker,
}

impl Work {
    fn new(make: Maker, sides: &'static [Side]) -> Self {
        static MADE: AtomicUsize = AtomicUsize::new(0);
        let n = MADE.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("dux-programs-{}-{n}", std::process::id()));
        fs::create_dir_all(dir.join("local")).unwrap();
        let dir = dir.canonicalize().unwrap();
        fs::write(dir.join("local/qmldir"), "singleton Store 1.0 Store.qml\n").unwrap();
        let store = "pragma Singleton\nimport QtQuick\nQtObject {\n    property int n: 9\n    function bump(x: int): int { return n += x }\n}\n";
        fs::write(dir.join("local/Store.qml"), store).unwrap();
        fs::write(dir.join("shared.js"), ".pragma library\nvar offset = 3\nfunction plus(x) { return offset + x }\n")
            .unwrap();
        let jobs = std::env::var("JOBS").ok().and_then(|n| n.parse().ok()).unwrap_or(4);
        Self { dir, made: AtomicUsize::new(0), sides, jobs, make }
    }

    /// What each program prints on each side.
    fn transcripts(&self, programs: &[String]) -> Vec<Vec<String>> {
        let mut files = Vec::new();
        for text in programs {
            let file = self.dir.join(format!("Case{}.qml", self.made.fetch_add(1, Ordering::Relaxed)));
            fs::write(&file, text).unwrap();
            files.push(file);
        }
        let parts: Vec<_> = files.chunks(BATCH).flat_map(|f| self.sides.iter().map(move |s| (*s, f))).collect();
        let (next, done) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
        std::thread::scope(|scope| {
            for _ in 0..self.jobs.min(parts.len()) {
                scope.spawn(|| {
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some((side, files)) = parts.get(i) else { break };
                        let texts = run(*side, files);
                        done.lock().unwrap().push((i, texts));
                    }
                });
            }
        });
        let mut done = done.into_inner().unwrap();
        done.sort_by_key(|(i, _)| *i);
        files.iter().for_each(|f| _ = fs::remove_file(f));
        let mut all = vec![Vec::new(); programs.len()];
        for (i, texts) in done {
            let start = i / self.sides.len() * BATCH;
            texts.into_iter().enumerate().for_each(|(n, text)| all[start + n].push(text));
        }
        if self.sides.last() == Some(&Side::Qt) {
            for texts in &mut all {
                let (ours, qt) = texts.split_at_mut(self.sides.len() - 1);
                qt[0] = as_worded(&qt[0], &ours[0]);
            }
        }
        all
    }

    /// The smallest program found that still differs as this one does.
    fn shrink(&self, mut list: Vec<u32>, mut texts: Vec<String>) -> (String, Vec<String>) {
        let mut text = (self.make)(&mut Choices::given(list.clone()));
        let kind = difference(&texts);
        let mut tried = std::collections::HashSet::new();
        let until = Instant::now() + Duration::from_secs(90);
        let mut from = 0;
        while Instant::now() < until {
            let mut some = Vec::new();
            let all = smaller(&list);
            let mut at = from;
            while at < all.len() && some.len() < BATCH * self.jobs / self.sides.len().min(self.jobs) {
                let mut c = Choices::given(all[at].clone());
                let less = (self.make)(&mut c);
                while c.taken.last() == Some(&0) {
                    c.taken.pop();
                }
                if less.len() <= text.len() && less != text && tried.insert(less.clone()) {
                    some.push((c.taken, less, at));
                }
                at += 1;
            }
            if some.is_empty() {
                if from == 0 {
                    break;
                }
                from = 0;
                continue;
            }
            let programs: Vec<_> = some.iter().map(|s| s.1.clone()).collect();
            let found = self.transcripts(&programs).into_iter().zip(some).find(|(t, _)| difference(t) == kind);
            match found {
                Some((new, (choices, less, i))) => {
                    // What was tried before wouldn't work now either, mostly.
                    let share = i as f64 / all.len() as f64;
                    (list, text, texts) = (choices, less, new);
                    from = (smaller(&list).len() as f64 * share) as usize;
                }
                None => from = at,
            }
        }
        (text, texts)
    }
}

/// Of a call that a built-in function refuses Qt says only `Type error`, where we say what is wrong, and sometimes it
/// doesn't know in which file it is: such a line becomes ours.
fn as_worded(qt: &str, ours: &str) -> String {
    // Its line is a wild number then.
    let place = |before: &str| match before.trim_end_matches(": ").rsplit_once(':') {
        Some((file, line)) if line.len() > 6 && line.bytes().all(|b| b.is_ascii_digit()) => file.to_owned(),
        _ => before.to_owned(),
    };
    let mut ours = ours.lines();
    let mut out = String::with_capacity(qt.len());
    for line in qt.lines() {
        let same = ours.next().filter(|o| {
            let nowhere = line.strip_prefix("W <Unknown File>: ");
            nowhere.is_some_and(|what| o.starts_with("W file:") && o.ends_with(&format!(": {what}")))
                || line.split_once("TypeError: Type error").is_some_and(|(before, after)| {
                    o.strip_prefix(&place(before)).is_some_and(|o| o.contains("TypeError: ") && o.ends_with(after))
                })
        });
        out += same.unwrap_or(line);
        out.push('\n');
    }
    out
}

/// Whether a program of ours was refused or crashed.
fn has_failed(text: &str) -> bool {
    text.ends_with("! ends here\n") || text.lines().any(|l| l.starts_with("! ") && l != "! no Qt.quit() or done")
}

/// Which side is the odd one, and what about, so that shrinking stays with it. None if all are the same, or Qt crashed.
fn difference(texts: &[String]) -> Option<String> {
    let first = &texts[0];
    if texts.iter().all(|t| t == first) || texts.last().is_some_and(|t| texts.len() > 2 && t.ends_with("! ends here\n"))
    {
        return None;
    }
    let odd = if texts[..2].iter().all(|t| t == first) { "Qt" } else { "compiled" };
    let other = if odd == "Qt" { &texts[2] } else { &texts[1] };
    let (a, b) = first.lines().zip(other.lines()).find(|(a, b)| a != b).unwrap_or(("(end)", "(end)"));
    // The words without what was in them.
    let words = |line: &str| {
        let line = line.split_once("qml:").map_or(line, |(_, l)| l);
        let mut words: Vec<_> =
            line.split(|c: char| !c.is_ascii_alphabetic()).filter(|w| w.len() > 3).take(5).map(str::to_owned).collect();
        words.dedup();
        words.join(" ")
    };
    Some(format!("{odd}: {} | {}", words(a), words(b)))
}

/// The number of the first line that isn't the same on all sides, and what each says there.
fn first_difference(texts: &[String], sides: &[Side]) -> Option<(usize, String)> {
    let at = |text: &String, n: usize| text.lines().nth(n).map(str::to_owned);
    let most = texts.iter().map(|t| t.lines().count()).max()?;
    let n = (0..most).find(|n| texts.iter().any(|t| at(t, *n) != at(&texts[0], *n)))?;
    let said = sides.iter().zip(texts);
    Some((n + 1, said.map(|(s, t)| format!("{s:?}: {}\n", at(t, n).as_deref().unwrap_or("(nothing)"))).collect()))
}

fn compare(make: Maker, first: u64, count: usize, sides: &'static [Side]) {
    let work = Work::new(make, sides);
    let lists: Vec<_> = (0..count as u64)
        .map(|i| {
            let mut c = Choices::random(first.wrapping_add(i));
            let text = make(&mut c);
            (first.wrapping_add(i), c.taken, text)
        })
        .collect();
    let programs: Vec<_> = lists.iter().map(|l| l.2.clone()).collect();
    let all = work.transcripts(&programs);
    let crashed: Vec<_> =
        (0..all.len()).filter(|i| all[*i].len() > 2 && all[*i][2].ends_with("! ends here\n")).collect();
    let failed: Vec<_> = (0..all.len()).filter(|i| all[*i][..2].iter().any(|t| has_failed(t))).collect();
    let endless: Vec<_> =
        (0..all.len()).filter(|i| all[*i][..2].iter().any(|t| t.ends_with("! no Qt.quit() or done\n"))).collect();
    let lines: usize = all.iter().map(|t| t[0].lines().count()).sum();
    let keep = std::env::var_os("DUX_PROGRAM_KEEP");
    let mut kinds = std::collections::BTreeMap::<String, Vec<usize>>::new();
    // One that doesn't come again is no use to shrink: it lies in when things happen, not in what the program does.
    let differing: Vec<_> = (0..all.len()).filter(|i| difference(&all[*i]).is_some()).collect();
    let again = work.transcripts(&differing.iter().map(|i| programs[*i].clone()).collect::<Vec<_>>());
    let once: Vec<_> = differing.iter().zip(again).filter(|(_, t)| difference(t).is_none()).map(|(i, _)| *i).collect();
    let keep_one = |i: usize| {
        let Some(dir) = &keep else { return };
        let dir = Path::new(dir).join(lists[i].0.to_string());
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("Case.qml"), &lists[i].2).unwrap();
        sides.iter().zip(&all[i]).for_each(|(s, t)| fs::write(dir.join(format!("{s:?}")), t).unwrap());
    };
    endless.iter().chain(&crashed).chain(&failed).for_each(|i| keep_one(*i));
    if count == 1 {
        keep_one(0)
    }
    for (i, texts) in all.iter().enumerate() {
        if let Some(mut kind) = difference(texts) {
            if once.contains(&i) {
                kind = format!("{ONCE}{kind}");
            }
            keep_one(i);
            kinds.entry(kind).or_default().push(i);
        }
    }
    eprintln!(
        "{count} programs from seed {first}, {lines} lines, {} crash Qt, {} don't load or crash here, {} differ in {} ways",
        crashed.len(),
        failed.len(),
        differing.len(),
        kinds.len()
    );
    if !once.is_empty() {
        eprintln!("not repeatable: seeds {:?}", once.iter().map(|i| lists[*i].0).collect::<Vec<_>>());
    }
    // So many may differ from Qt in ways that are noted already. Compiled and in the VM they do the same, always.
    let is_noted = differing.len() as u64 <= number("DUX_PROGRAM_NOTED", 0) && kinds.keys().all(|k| k.contains("Qt: "));
    if is_noted {
        for (kind, which) in std::mem::take(&mut kinds) {
            eprintln!("noted: {kind}, seeds {:?}", which.iter().map(|i| lists[*i].0).collect::<Vec<_>>());
        }
    }
    let most = number("DUX_PROGRAM_SHRINK", 5) as usize;
    let mut report = String::new();
    // Those that come again are the ones to look at first.
    let mut kinds: Vec<_> = kinds.into_iter().collect();
    kinds.sort_by_key(|(kind, _)| kind.starts_with(ONCE));
    for (kind, which) in kinds.iter().take(most) {
        let i = *which.iter().min_by_key(|i| lists[**i].2.len()).unwrap();
        let (text, texts) = if kind.starts_with(ONCE) {
            (lists[i].2.clone(), all[i].clone())
        } else {
            work.shrink(lists[i].1.clone(), all[i].clone())
        };
        let seeds: Vec<_> = which.iter().map(|i| lists[*i].0).collect();
        // Without what all have.
        let helpers: std::collections::HashSet<_> = HELPERS.lines().map(str::trim).filter(|l| l.len() > 3).collect();
        let own: Vec<_> = text.lines().filter(|l| !helpers.contains(l.trim())).collect();
        let start = report.len();
        _ = writeln!(report, "== {kind}, seeds {seeds:?}, the smallest of {}:", lists[i].0);
        if let Some((n, sides)) = first_difference(&texts, sides) {
            _ = writeln!(report, "-- line {n} is the first that differs\n{sides}-- the program");
        }
        _ = writeln!(report, "{}", own.join("\n"));
        for (side, text) in sides.iter().zip(&texts) {
            // All of the first, and what the others have in place of its lines.
            let lines: Vec<_> = text.lines().collect();
            let first: Vec<_> = texts[0].lines().collect();
            let same = lines.iter().zip(&first).take_while(|(a, b)| a == b).count();
            let from = if *side == sides[0] { 0 } else { same.saturating_sub(1) };
            _ = writeln!(
                report,
                "-- {side:?}{}\n{}",
                if from > 0 { ", from there" } else { "" },
                lines[from..].join("\n")
            );
        }
        // Each takes a while.
        eprintln!("{}", &report[start..]);
    }
    for (kind, which) in kinds.iter().skip(most) {
        _ = writeln!(report, "== {kind}, seeds {:?}", which.iter().map(|i| lists[*i].0).collect::<Vec<_>>());
    }
    fs::remove_dir_all(&work.dir).unwrap();
    assert!(
        kinds.is_empty(),
        "\n{report}\n{} of {count} programs differ. Fix it, or note it in tests/conformance/NOTES.md and keep the \
         generator from writing it. `cargo xtask programs <seed>` runs one of them again.",
        differing.len()
    );
    let failed: Vec<_> = failed.iter().map(|i| lists[*i].0).collect();
    assert!(failed.is_empty(), "programs that don't load or crash here: seeds {failed:?}");
    let endless: Vec<_> = endless.iter().map(|i| lists[*i].0).collect();
    assert!(endless.is_empty(), "programs that never end: seeds {endless:?}");
}

fn number(name: &str, default: u64) -> u64 {
    std::env::var(name).map_or(default, |s| s.parse().unwrap())
}

#[test]
fn compiled_programs_do_as_in_the_vm() {
    let sides = &[Side::Compiled, Side::Vm];
    compare(program, number("DUX_PROGRAM_SEED", 0), number("DUX_PROGRAM_COUNT", 160) as usize, sides);
}

#[test]
fn compiled_rows_come_and_go_as_in_the_vm() {
    let sides = &[Side::Compiled, Side::Vm];
    compare(rows, number("DUX_PROGRAM_SEED", 0), number("DUX_PROGRAM_COUNT", 160) as usize, sides);
}

#[test]
#[should_panic(expected = "don't load or crash here: seeds [0]")]
fn a_program_that_all_refuse_fails() {
    compare(|_| "import QtQuick\nItem { nothing: 1 }\n".into(), 0, 1, &[Side::Compiled, Side::Vm]);
}

#[test]
#[ignore = "needs Qt 6.12.1"]
fn programs_do_as_on_qt() {
    compare(
        program,
        number("DUX_PROGRAM_SEED", 0),
        number("DUX_PROGRAM_COUNT", 1000) as usize,
        &[Side::Compiled, Side::Vm, Side::Qt],
    );
}

#[test]
#[ignore = "needs Qt 6.12.1"]
fn rows_come_and_go_as_on_qt() {
    compare(
        quiet_rows,
        number("DUX_PROGRAM_SEED", 0),
        number("DUX_PROGRAM_COUNT", 1000) as usize,
        &[Side::Compiled, Side::Vm, Side::Qt],
    );
}
