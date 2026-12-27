//! Runs files of tests as Qt's `qmltestrunner` does, with the options scripts give it.

use std::cell::Cell;
use std::fs::{self, File};
use std::io::{Write, stdout};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use dux_engine::console::Logger;
use dux_engine::{Engine, Error, Obj, SigId};
use dux_quick::host::Host;
use dux_quick::item::{self, item as i};
use dux_quick::window::{self, WINDOW, window as w};
use dux_rune::headless::Desktop;
use dux_scene::{App, AppEvent, Platform};
use dux_services::env::Env;
use dux_test::report::{Detail, Report};
use dux_test::session::Session;

use crate::documents::{Documents, url_of};
use crate::generation::stack_room;

const NAME: &str = "qmltestrunner";
/// How long Qt lets a function run.
const LIMIT: Duration = Duration::from_secs(300);
/// Of a window around an item without a size.
const SIDE: f64 = 200.0;

const HELP: &str = " Usage: qmltestrunner [options] [Case::test_function[:tag]]...
    By default, all test functions will be run.

 -input dir/file     : The folder with the test cases, or one of them. The working directory without it.
 -import dir         : A folder with modules. They come before the built-in ones of the same name.
 -o filename,txt     : Where to write the results. Use - for stdout.
 -silent             : Print failures only
 -v1                 : Print the start of each test function
 -functions          : List the test functions
 -help               : This help
";

/// The arguments for the runner, when the program was started as it: by that name, or with `test`.
pub fn is_meant(arguments: &[String]) -> Option<&[String]> {
    let (program, rest) = arguments.split_first()?;
    if Path::new(program).file_name().is_some_and(|n| n.to_string_lossy().starts_with(NAME)) {
        return Some(rest);
    }
    rest.split_first().filter(|(first, _)| *first == "test").map(|(_, rest)| rest)
}

#[derive(Default)]
struct Options {
    input: Option<PathBuf>,
    imports: Vec<PathBuf>,
    outputs: Vec<String>,
    detail: Detail,
    lists: bool,
    wanted: Vec<String>,
}

enum Asked {
    Run(Options),
    Help,
}

fn parse(arguments: &[String]) -> Result<Asked, String> {
    let mut options = Options::default();
    let mut rest = arguments.iter();
    while let Some(argument) = rest.next() {
        let mut value = || rest.next().ok_or_else(|| format!("{argument} needs a value"));
        match argument.as_str() {
            "-input" => options.input = Some(value()?.into()),
            "-import" => options.imports.push(value()?.into()),
            "-o" => options.outputs.push(value()?.clone()),
            "-silent" => options.detail = Detail::Failures,
            "-v1" => options.detail = Detail::Starts,
            "-functions" => options.lists = true,
            "-help" | "--help" | "-h" => return Ok(Asked::Help),
            // What they ask for is so already.
            "-txt" | "-nocrashhandler" => {}
            flag if flag.starts_with('-') => return Err(format!("Unknown option: '{flag}'\n\n{HELP}")),
            function => options.wanted.push(function.to_owned()),
        }
    }
    Ok(Asked::Run(options))
}

fn sink(output: &str) -> Result<Box<dyn Write>, String> {
    let (name, format) = output.rsplit_once(',').unwrap_or((output, "txt"));
    if format != "txt" {
        return Err(format!("The format '{format}' isn't supported, only txt"));
    }
    if name == "-" {
        return Ok(Box::new(stdout()));
    }
    File::create(name).map(|f| Box::new(f) as _).map_err(|e| format!("Can't write to '{name}': {e}"))
}

/// The files of tests below a folder, by path.
fn collect(dir: &Path, files: &mut Vec<PathBuf>) {
    for path in fs::read_dir(dir).into_iter().flatten().flatten().map(|f| f.path()) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if path.is_dir() {
            collect(&path, files);
        } else if name.starts_with("tst_") && name.ends_with(".qml") {
            files.push(path);
        }
    }
}

fn find(input: &Path) -> Result<Vec<PathBuf>, String> {
    let cwd = std::env::current_dir().unwrap_or_default();
    let Ok(path) = crate::documents::real(input) else {
        return Err(format!("'{}' does not exist under '{}'.", input.display(), cwd.display()));
    };
    if path.is_file() {
        return Ok(vec![path]);
    }
    let mut files = Vec::new();
    collect(&path, &mut files);
    files.sort();
    if files.is_empty() {
        let name = input.display();
        return Err(format!("The directory '{name}' does not contain any test files matching 'tst_*.qml'"));
    }
    Ok(files)
}

pub fn run(arguments: &[String], app: crate::App) -> i32 {
    match parse(arguments).and_then(|asked| match asked {
        Asked::Help => {
            print!("{HELP}");
            Ok(0)
        }
        Asked::Run(options) => run_with(options, app),
    }) {
        Ok(code) => code,
        Err(why) => {
            eprintln!("{why}");
            1
        }
    }
}

fn run_with(options: Options, app: crate::App) -> Result<i32, String> {
    let Options { input, imports, outputs, detail, lists, wanted } = options;
    let files = find(&input.unwrap_or_else(|| ".".into()))?;
    let outputs = if outputs.is_empty() { vec!["-".to_owned()] } else { outputs };
    let sinks = outputs.iter().map(|o| sink(o)).collect::<Result<Vec<_>, _>>()?;
    let imports = imports.iter().map(|dir| std::path::absolute(dir).unwrap_or_else(|_| dir.clone())).collect();
    dux_rune::text::warm_up();
    let report = Rc::new(Report::new(NAME, sinks, detail, wanted, lists));
    let desktop = Desktop::rendered("");
    let failed = Rc::new(Cell::new(0));
    report.start();
    let tests = Tests {
        app,
        desktop: desktop.clone(),
        report: report.clone(),
        files: files.into_iter(),
        imports,
        now: None,
        failed: failed.clone(),
    };
    desktop.run(Box::new(tests));
    let unknown = report.unknown();
    if !unknown.is_empty() {
        let names: String = unknown.iter().map(|name| format!("\n    {name}()")).collect();
        return Err(format!("Could not find the following test functions:{names}"));
    }
    // As Qt. Unix keeps only eight bits.
    Ok(failed.get().min(127))
}

/// A file whose cases run.
struct Running {
    engine: Engine,
    session: Rc<Session>,
    window: Obj,
    quits: Rc<Cell<bool>>,
}

struct Tests {
    app: crate::App,
    desktop: Rc<Desktop>,
    report: Rc<Report>,
    files: std::vec::IntoIter<PathBuf>,
    imports: Vec<PathBuf>,
    now: Option<Running>,
    failed: Rc<Cell<i32>>,
}

impl Tests {
    /// Starts with the next file that loads. The end of the program after the last.
    fn next(&mut self) {
        while self.now.is_none() {
            let Some(file) = self.files.next() else {
                self.failed.set(self.report.end() as i32);
                return self.desktop.exit(0);
            };
            self.now = self.load(&file);
        }
    }

    fn load(&self, file: &Path) -> Option<Running> {
        let documents = Documents::open_with(file, None, Env::current(), None, self.imports.clone(), &self.app);
        let engine = Engine::new(documents);
        let session = Rc::new(Session::new(self.report.clone()));
        self.equip(&engine, &session);
        let quits = Rc::new(Cell::new(false));
        let quit = quits.clone();
        engine.on_quit(move |_| quit.set(true));
        let create = || {
            #[cfg(feature = "native")]
            self.app.connect_services(&engine)?;
            engine.create(&url_of(file))
        };
        let root = match create() {
            Ok(root) if item::is_item(&root) => root,
            Ok(root) => {
                root.destroy();
                self.broken(file, &[Error::new("The root of a file of tests has to be an Item")]);
                engine.shut_down();
                return None;
            }
            Err(all) => {
                self.broken(file, &all);
                engine.shut_down();
                return None;
            }
        };
        let window = window_around(&root, &file.file_stem().unwrap_or_default().to_string_lossy());
        Some(Running { engine, session, window, quits })
    }

    fn equip(&self, engine: &Engine, session: &Rc<Session>) {
        engine.set_waker(self.desktop.waker());
        engine.set_stack(stack_room());
        engine.provide(Rc::new(Host::new(self.desktop.clone())));
        engine.provide(session.clone());
        crate::generation::register(engine, &Env::current());
        self.app.install(engine);
        let (weak, log) = (engine.downgrade(), Rc::downgrade(session));
        let logger = Logger(Box::new(move |category, level, text| {
            if let Some((e, session)) = weak.upgrade().zip(log.upgrade()) {
                session.log(&e, category, level, text);
            }
        }));
        engine.provide(Rc::new(logger));
        let (weak, log) = (engine.downgrade(), Rc::downgrade(session));
        engine.on_warning(move |error| {
            if let Some((e, session)) = weak.upgrade().zip(log.upgrade()) {
                session.warning(&e, error);
            }
        });
    }

    fn broken(&self, file: &Path, errors: &[Error]) {
        self.report.enter(&file.file_stem().unwrap_or_default().to_string_lossy(), "compile", "");
        let place = |e: &Error| e.url.as_ref().map_or(String::new(), |u| format!("{u}:{}", e.line));
        let path = |e: &Error| e.url.as_deref().map_or("", |u| u.strip_prefix("file://").unwrap_or(u)).to_owned();
        let line = |e: &Error| format!("\n    {}:{},{}: {}", path(e), e.line, e.column, e.message);
        let lines: String = errors.iter().map(line).collect();
        let text = format!("\n  {} produced {} error(s):{lines}", file.display(), errors.len());
        self.report.message("QWARN", &text, "", |_| false);
        if let Some(first) = errors.first() {
            self.report.fail(&first.message, &place(first));
        }
        self.report.leave();
    }

    fn end_file(&mut self) {
        let Some(Running { engine, window, .. }) = self.now.take() else { return };
        window.destroy();
        engine.shut_down();
    }
}

/// The window an item is shown in, as large as it.
fn window_around(root: &Obj, title: &str) -> Obj {
    let window = Obj::of(root.engine(), &WINDOW);
    window.set(w::TITLE, title);
    root.set_parent(Some(&window));
    item::set_parent_item(root, window.obj(w::CONTENT_ITEM).as_ref());
    for (from, to) in [(i::WIDTH, w::WIDTH), (i::HEIGHT, w::HEIGHT)] {
        let size = root.num(from);
        window.set(to, if size > 0.0 { size } else { SIDE });
        let window = window.downgrade();
        root.on(SigId::changed(from), move |root, _| {
            if let Some(window) = window.upgrade() {
                window.set(to, root.num(from));
            }
        });
    }
    window.set(w::VISIBLE, true);
    window
}

impl App for Tests {
    fn start(&mut self) {
        self.next();
    }

    fn wake(&mut self) {
        let Some(running) = &self.now else { return };
        let Running { engine, session, window, quits } = running;
        engine.poll_events();
        if window::scene_of(window).is_some_and(|s| s.is_active()) {
            session.start(engine);
        }
        if self.report.quiet_since().elapsed() > LIMIT {
            self.report.fail("Test function timed out", "");
            self.report.leave();
            self.failed.set(self.report.end() as i32);
            return self.desktop.exit(0);
        }
        if session.is_started() && (session.is_done() || quits.get() && session.is_idle()) {
            self.end_file();
            self.next();
        }
    }

    fn deadline(&self) -> Option<Instant> {
        let end = self.report.quiet_since() + LIMIT;
        self.now.as_ref()?.engine.event_deadline().map_or(Some(end), |t| Some(t.min(end)))
    }

    fn has_incubators(&self) -> bool {
        self.now.as_ref().is_some_and(|r| r.engine.has_incubators())
    }

    fn incubate_until(&mut self, deadline: Instant) {
        if let Some(running) = &self.now {
            running.engine.incubate_until(deadline);
        }
    }

    fn event(&mut self, _: AppEvent) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn is_the_runner_by_name_or_by_its_first_argument() {
        assert_eq!(is_meant(&words("/usr/bin/qmltestrunner6 -input a")), Some(&words("-input a")[..]));
        assert_eq!(is_meant(&words("dux-rune test -input a")), Some(&words("-input a")[..]));
        assert_eq!(is_meant(&words("dux-rune -p test")), None);
        assert_eq!(is_meant(&[]), None);
    }

    #[test]
    fn options_as_scripts_give_them() {
        let Ok(Asked::Run(o)) = parse(&words("-import m -input t -o -,txt Case::test_a")) else { panic!() };
        assert_eq!((o.input, o.imports), (Some("t".into()), vec!["m".into()]));
        assert_eq!((o.outputs, o.wanted), (words("-,txt"), words("Case::test_a")));
        assert!(parse(&words("-bad")).is_err_and(|e| e.starts_with("Unknown option: '-bad'")));
        assert!(parse(&words("-input")).is_err());
        assert!(sink("x,junitxml").is_err());
    }
}
