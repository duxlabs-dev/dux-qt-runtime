//! What is printed about a run, line for line as Qt's `qmltestrunner` does.

use std::cell::{Cell, RefCell};
use std::io::Write;
use std::time::Instant;

use dux_engine::Value;

/// How much of it is wanted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Detail {
    Failures,
    #[default]
    Results,
    /// Also the start of each function.
    Starts,
}

#[derive(Default)]
struct Function {
    case: String,
    name: String,
    tag: String,
    failed: bool,
    skipped: bool,
    expected: Option<Expected>,
    ignored: Vec<Value>,
    forbidden: Vec<Value>,
}

/// A failure that is known.
struct Expected {
    why: String,
    goes_on: bool,
}

/// Values a check compared.
pub struct Compared<'a> {
    pub actual: &'a str,
    pub expected: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum After {
    GoesOn,
    Stops,
}

type Sink = RefCell<Box<dyn Write>>;

pub struct Report {
    out: Vec<Sink>,
    detail: Detail,
    /// The functions to run, or all: `Case::test_name` or `Case::test_name:tag`.
    wanted: Vec<String>,
    /// Only name the functions.
    lists: bool,
    found: RefCell<Vec<String>>,
    program: String,
    now: RefCell<Function>,
    passed: Cell<u32>,
    failed: Cell<u32>,
    skipped: Cell<u32>,
    started: Instant,
    /// When the function that runs began.
    entered: Cell<Instant>,
}

impl Report {
    pub fn new(program: &str, out: Vec<Box<dyn Write>>, detail: Detail, wanted: Vec<String>, lists: bool) -> Self {
        Self {
            out: out.into_iter().map(RefCell::new).collect(),
            detail,
            wanted,
            lists,
            found: RefCell::default(),
            program: program.into(),
            now: RefCell::default(),
            passed: Cell::default(),
            failed: Cell::default(),
            skipped: Cell::default(),
            started: Instant::now(),
            entered: Cell::new(Instant::now()),
        }
    }

    /// For cases a config runs itself: nobody asked for a report.
    pub fn silent() -> Self {
        Self::new("", Vec::new(), Detail::Failures, Vec::new(), false)
    }

    pub fn is_silent(&self) -> bool {
        self.out.is_empty()
    }

    fn print(&self, text: &str) {
        for out in &self.out {
            // A reader that went away is no failure of the tests.
            _ = writeln!(out.borrow_mut(), "{text}");
        }
    }

    pub fn start(&self) {
        if self.lists {
            return;
        }
        if self.detail == Detail::Failures {
            return self.print(&format!("Testing {}", self.program));
        }
        self.print(&format!("********* Start testing of {} *********", self.program));
        self.print(&format!("Config: Using Dux Qt Runtime {}", env!("CARGO_PKG_VERSION")));
    }

    /// The totals. Gives how many failed.
    pub fn end(&self) -> u32 {
        if self.lists {
            return 0;
        }
        let (passed, failed, skipped) = (self.passed.get(), self.failed.get(), self.skipped.get());
        let ms = self.started.elapsed().as_millis();
        self.print(&format!("Totals: {passed} passed, {failed} failed, {skipped} skipped, 0 blacklisted, {ms}ms"));
        if self.detail != Detail::Failures {
            self.print(&format!("********* Finished testing of {} *********", self.program));
        }
        failed
    }

    fn function(&self) -> String {
        let f = self.now.borrow();
        let case = if f.case.is_empty() { String::new() } else { format!("{}::", f.case) };
        let name = if f.name.is_empty() { "UnknownTestFunc" } else { &f.name };
        format!("{}::{case}{name}({})", self.program, f.tag)
    }

    fn line(&self, kind: &str, text: &str, place: &str) {
        let is_result = matches!(kind, "FAIL!" | "XPASS");
        if self.detail == Detail::Failures && !is_result {
            return;
        }
        let space = if text.is_empty() { "" } else { " " };
        self.print(&format!("{kind:<7}: {}{space}{text}", self.function()));
        if !place.is_empty() {
            self.print(&format!("   Loc: [{place}]"));
        }
    }

    /// Since when the same function runs, or nothing does.
    pub fn quiet_since(&self) -> Instant {
        self.entered.get()
    }

    pub fn enter(&self, case: &str, name: &str, tag: &str) {
        self.entered.set(Instant::now());
        self.now.replace(Function { case: case.into(), name: name.into(), tag: tag.into(), ..Function::default() });
        if self.detail == Detail::Starts {
            self.line("INFO", "entering", "");
        }
    }

    /// The end of a function. Whether it passed.
    pub fn leave(&self) -> bool {
        self.miss_messages();
        let (failed, skipped) = (self.is_failed(), self.is_skipped());
        if !failed && !skipped {
            self.line("PASS", "", "");
        }
        self.count();
        !failed && !skipped
    }

    fn count(&self) {
        let count = match (self.is_failed(), self.is_skipped()) {
            (true, _) => &self.failed,
            (_, true) => &self.skipped,
            _ if self.now.borrow().name.is_empty() => return,
            _ => &self.passed,
        };
        count.set(count.get() + 1);
        self.now.take();
    }

    /// The end of one without any data, which counts for nothing unless asking for it failed or skipped it.
    pub fn abandon(&self) {
        if self.is_failed() || self.is_skipped() {
            return self.count();
        }
        self.now.take();
    }

    fn miss_messages(&self) {
        let ignored = std::mem::take(&mut self.now.borrow_mut().ignored);
        for pattern in &ignored {
            self.line("INFO", &format!("Did not receive message: \"{}\"", pattern.text()), "");
        }
        if !ignored.is_empty() {
            self.fail("Not all expected messages were received", "");
        }
    }

    pub fn is_failed(&self) -> bool {
        self.now.borrow().failed
    }

    pub fn is_skipped(&self) -> bool {
        self.now.borrow().skipped
    }

    pub fn fail(&self, text: &str, place: &str) {
        self.now.borrow_mut().failed = true;
        self.line("FAIL!", text, &shown(place));
    }

    pub fn skip(&self, text: &str, place: &str) {
        self.now.borrow_mut().skipped = true;
        self.line("SKIP", text, &shown(place));
    }

    pub fn warn(&self, text: &str, place: &str) {
        self.line("WARNING", text, &shown(place));
    }

    pub fn expect(&self, tag: &str, why: &str, goes_on: bool) {
        let mut now = self.now.borrow_mut();
        if tag.is_empty() || tag == now.tag {
            now.expected = Some(Expected { why: why.into(), goes_on });
        }
    }

    /// The body of a test is over.
    pub fn called(&self) {
        if self.now.borrow_mut().expected.take().is_some() && !self.is_failed() && !self.is_skipped() {
            self.fail("QEXPECT_FAIL was called without any subsequent verification statements", "");
        }
    }

    pub fn check(&self, ok: bool, text: &str, place: &str, compared: Option<Compared<'_>>) -> After {
        let expected = self.now.borrow_mut().expected.take();
        match (ok, expected) {
            (true, None) => After::GoesOn,
            (true, Some(_)) => {
                let text = compared.map_or(text, |_| "QCOMPARE(, ) returned TRUE unexpectedly.");
                self.now.borrow_mut().failed = true;
                self.line("XPASS", text, &shown(place));
                After::Stops
            }
            (false, Some(known)) => {
                self.line("XFAIL", &known.why, &shown(place));
                if known.goes_on { After::GoesOn } else { After::Stops }
            }
            (false, None) => {
                let values =
                    compared.map(|c| format!("\n   Actual   (): {}\n   Expected (): {}", c.actual, c.expected));
                self.fail(&(text.to_owned() + &values.unwrap_or_default()), place);
                After::Stops
            }
        }
    }

    pub fn ignore(&self, pattern: Value) {
        self.now.borrow_mut().ignored.push(pattern);
    }

    pub fn forbid(&self, pattern: Value) {
        self.now.borrow_mut().forbidden.push(pattern);
    }

    /// Something was logged. `fits` tells whether a pattern a test gave is for it.
    pub fn message(&self, kind: &str, shown: &str, place: &str, fits: impl Fn(&Value) -> bool) {
        if kind == "QWARN" {
            // Matching runs code of the test.
            let (ignored, forbidden) = {
                let now = self.now.borrow();
                (now.ignored.clone(), now.forbidden.clone())
            };
            if let Some(at) = ignored.iter().position(&fits) {
                self.now.borrow_mut().ignored.remove(at);
                return;
            }
            if forbidden.iter().any(&fits) {
                let text = shown.strip_prefix("qml: ").unwrap_or(shown);
                self.now.borrow_mut().failed = true;
                // The place of a message stays a url.
                let url = place.rsplit_once(':').map_or(String::new(), |(url, line)| format!("{url}({line})"));
                return self.line("FAIL!", &format!("Received a warning that resulted in a failure:\n{text}"), &url);
            }
        }
        self.line(kind, shown, "");
    }

    pub fn measured(&self, total: f64, times: f64) {
        let f = self.now.borrow();
        let tag = if f.tag.is_empty() { String::new() } else { format!("\"{}\"", f.tag) };
        let each = total / times.max(1.0);
        self.print(&format!(
            "RESULT : {}:{tag}\n     {each} msecs per iteration (total: {total}, iterations: {times})",
            f.name
        ));
    }

    /// Whether to run a function, or with a tag that row of its data.
    pub fn is_wanted(&self, case: &str, name: &str, tag: Option<&str>) -> bool {
        if self.wanted.is_empty() {
            return true;
        }
        let function = format!("{case}::{name}");
        self.wanted.iter().any(|w| {
            let Some(rest) = w.strip_prefix(&function) else { return false };
            let row = rest.strip_prefix(':');
            if !rest.is_empty() && row.is_none() {
                return false;
            }
            let fits = row.is_none() || row == tag;
            if fits || self.lists {
                self.found.borrow_mut().push(w.clone());
            }
            tag.is_none() || fits
        })
    }

    pub fn list(&self, case: &str, name: &str) -> bool {
        if self.lists {
            self.print(&format!("{case}::{name}()"));
        }
        self.lists
    }

    /// The functions and rows asked for that no case has.
    pub fn unknown(&self) -> Vec<String> {
        let found = self.found.borrow();
        self.wanted.iter().filter(|w| !found.contains(w)).cloned().collect()
    }
}

/// `file:///dir/a.qml:3` as `/dir/a.qml(3)`.
fn shown(place: &str) -> String {
    let place = place.strip_prefix("file://").unwrap_or(place);
    match place.rsplit_once(':') {
        Some((path, line)) if line.bytes().all(|b| b.is_ascii_digit()) => format!("{path}({line})"),
        _ => place.into(),
    }
}
