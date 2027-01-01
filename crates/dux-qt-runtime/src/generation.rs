//! One life of a config, from being loaded until it is reloaded or the program ends.
//!
//! Ported from src/core/rootwrapper.cpp and src/core/generation.cpp of dux-qt-runtime (LGPL-3.0-only).

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use dux_engine::builtin::Level as Said;
use dux_engine::link::without_query;
use dux_engine::link_ahead::LinkAhead;
use dux_engine::{Engine, Error, Obj};
use dux_quick::host::Host;
use dux_scene::Platform;
use dux_services::Waker;
use dux_services::icons::IconThemeIndex;
use dux_services::io::Interest;
use dux_services::ipc::Server;
use dux_services::launch::Launch;
use dux_services::log;
use dux_services::log::{Category, DEFAULT, Level, Logger};
use dux_services::paths::ShellPaths;
use dux_shell::{IpcSignalHandler, ShellConfig, window_around};

use crate::ahead::Ahead;
use crate::documents::{Documents, Files, url_of};
use crate::hints::Hints;
use crate::rest::{Last, Rest, SETTLE};

/// Where Qt logs handlers that take parameters nobody declared.
const CONTEXT: Category = Category::new("qt.qml.context", Level::Debug);
const SCENE: Category = Category::new("scene", Level::Debug);
const SOCKET: Category = Category::new("quickshell.io.socket", Level::Debug);
/// Members that hide one of a base. Quiet unless a rule asks for it, for configs that also run with an older Qt, which
/// has no word against it.
const OVERRIDES: Category = Category::new("qt.qml.propertyCache.append", Level::Critical);
/// Where Qt logs what `console` prints.
const CONSOLE: Category = Category::new("qml", Level::Debug);

/// What stays the same over reloads.
pub struct Setup {
    pub app: crate::App,
    pub launch: Launch,
    pub logger: Logger,
    pub platform: Rc<dyn Platform>,
    pub wake: Waker,
    pub icons: Rc<RefCell<IconThemeIndex>>,
    pub desktop: dux_shell::LazyEntries,
    pub ahead: Arc<Ahead>,
    /// Other processes reach the instance here.
    pub server: Option<Server>,
    pub cwd: PathBuf,
    /// The code of `Qt.quit()` and `Qt.exit()`.
    pub quit: Cell<Option<i32>>,
    /// `Quickshell.reload(hard)` was called.
    pub reload: Cell<Option<bool>>,
}

impl AsRef<ShellPaths> for Setup {
    fn as_ref(&self) -> &ShellPaths {
        &self.launch.paths
    }
}

pub struct Generation {
    #[cfg(feature = "native")]
    pub layers: crate::native::Layers,
    pub engine: Engine,
    pub documents: Documents,
    pub root: Obj,
    later: Later,
    /// Notes what was used, once things are quiet.
    note: Rc<dyn Fn()>,
    /// Gives back what isn't needed, once things are quiet.
    rest: Rc<Rest>,
}

/// What the config needs only once somebody opens it.
#[derive(Clone)]
struct Later {
    /// Kept here, or nowhere.
    place: Option<Rc<PathBuf>>,
    /// What there is to do ahead. `None` before the first idle moment.
    work: Rc<RefCell<Option<LinkAhead>>>,
    /// The start is over.
    started: Rc<Cell<bool>>,
}

impl Later {
    fn new(cache: Option<&Path>, root: &Path) -> Self {
        Self { place: cache.map(|dir| Hints::place(dir, root).into()), work: Rc::default(), started: Rc::default() }
    }

    /// Adds what was used since the last call to what the next run has ready.
    fn note(&self, engine: &Engine) {
        let planned = engine.take_planned();
        let Some(place) = self.place.as_deref() else { return };
        // What the start needed, the next one links by itself.
        if self.started.replace(true) && !planned.is_empty() {
            let mut hints = Hints::read(place);
            hints.add(planned);
            // Without them the first use only takes longer.
            _ = hints.write(place);
        }
    }

    // A popup can stay open indefinitely. The idle linker only uses hints for
    // documents checked on a previous run, so save those checks at the same
    // quiet point as their hints, without waiting for a close.
    fn opened(&self, engine: &Engine, documents: &Documents) {
        if self.started.get() {
            documents.remember();
            self.note(engine);
            documents.deflate();
        }
    }

    /// Goes on having ready what the last runs used, until then. Says whether anything is left.
    fn go_on(&self, engine: &Engine, documents: &Documents, until: Instant) -> bool {
        let Some(place) = self.place.as_deref() else { return false };
        let mut work = self.work.borrow_mut();
        let work = work.get_or_insert_with(|| {
            let planned = Hints::read(place).into_planned();
            documents.fetch(planned.iter().map(|(url, _)| url.clone()));
            LinkAhead::new(planned)
        });
        documents.prepare(|| work.go_on(engine, || Instant::now() < until))
    }
}

/// A config that didn't load.
pub struct Failed {
    pub message: String,
    /// What to watch for it being fixed.
    pub files: Files,
}

fn place(documents: &Documents, e: &Error) -> String {
    let known = |n: u32| if n == 0 { "-1".to_owned() } else { n.to_string() };
    let url = documents.shown(e.url.as_deref().unwrap_or_default());
    format!("{url}[{}:{}]", known(e.line), known(e.column))
}

/// The one Qt logs it in, which hides `OVERRIDES` unless asked.
fn category(e: &Error) -> &'static Category {
    match e.category {
        Some(name) if name == OVERRIDES.name => &OVERRIDES,
        Some(name) if name == CONTEXT.name => &CONTEXT,
        Some(name) if name == SOCKET.name => &SOCKET,
        _ if nowhere(e) => &DEFAULT,
        _ => &SCENE,
    }
}

fn nowhere(e: &Error) -> bool {
    e.url.is_none() && e.line == 0 && e.column == 0
}

fn describe(documents: &Documents, e: &Error) -> String {
    if nowhere(e) {
        return e.message.clone();
    }
    if e.category == Some(CONTEXT.name) {
        // Not shortened, as it isn't one of the engine's own warnings.
        let url = without_query(e.url.as_deref().unwrap_or_default());
        return format!("{url}:{}:{} {}", e.line, e.column, e.message);
    }
    // What an object says of itself starts with its type.
    match e.message.split_once(": ").filter(|(name, _)| name.starts_with("QML ")) {
        Some((name, message)) => format!("{name} at {}: {message}", place(documents, e)),
        None => format!("{}: {}", place(documents, e), e.message),
    }
}

/// What nested calls may use of the main thread's stack, leaving some for drawing and the system.
pub fn stack_room() -> usize {
    const MIB: u64 = 1 << 20;
    #[cfg(unix)]
    let all = rustix::process::getrlimit(rustix::process::Resource::Stack).current.unwrap_or(8 * MIB);
    // What the linker gives by default.
    #[cfg(not(unix))]
    let all = MIB;
    usize::try_from((all.min(16 * MIB) * 3 / 4).max(MIB / 2)).unwrap_or(1 << 19)
}

// The first quiet timer can fire between asynchronous Loaders, before a scanned body has
// been requested. Keep the snapshot while creation is still running.
fn trim_documents(engine: &Engine, documents: &Documents) {
    if engine.has_incubators() {
        let docs = documents.clone();
        engine.after_with_engine(SETTLE, move |e| trim_documents(e, &docs));
    } else {
        documents.trim();
    }
}

#[cfg(all(feature = "native", target_os = "linux", target_env = "gnu"))]
struct NativeTrim(Cell<Option<u64>>);

#[cfg(all(feature = "native", target_os = "linux", target_env = "gnu"))]
pub(crate) fn first_native_frame(engine: &Engine) {
    engine.provided_or(|| {
        let timer = engine.after_with_engine(SETTLE, trim_heap);
        NativeTrim(Cell::new(Some(timer)))
    });
}

pub(crate) fn trim_heap(_engine: &Engine) {
    #[cfg(all(feature = "native", target_os = "linux", target_env = "gnu"))]
    if let Some(id) = _engine.provided::<NativeTrim>().and_then(|pending| pending.0.take()) {
        _engine.cancel(id);
    }
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    dux_quick::worker::submit(crate::heap::trim);
}

// A burst of closes during or after startup needs only one collection.
fn settle_after(engine: &Engine, delay: Duration, run: impl Fn(&Engine) + 'static) -> Rc<dyn Fn()> {
    let weak = engine.downgrade();
    let pending = Cell::new(None);
    let run = Rc::new(run);
    Rc::new(move || {
        let Some(engine) = weak.upgrade() else { return };
        if let Some(id) = pending.take() {
            engine.cancel(id);
        }
        let run = run.clone();
        pending.set(Some(engine.after_with_engine(delay, move |e| run(e))));
    })
}

pub(crate) fn register(engine: &Engine, env: &dux_services::env::Env) {
    dux_quick::register(engine);
    dux_controls::register_with_style(engine, dux_controls::style::Style::from_env(env.get("QT_QUICK_CONTROLS_STYLE")));
    dux_qt_labs::register(engine);
    #[cfg(feature = "pdf")]
    dux_pdf::register(engine);
    #[cfg(feature = "multimedia")]
    dux_multimedia::register(engine);
    dux_shell::register(engine);
    dux_test::register(engine);
}

pub(crate) fn register_config(engine: &Engine, env: &dux_services::env::Env, pragmas: &dux_services::launch::Pragmas) {
    register(engine, env);
    // QtQuick 6.12 exports Color, shadowing the shell's own palette.
    if pragmas.omarchy_load_patch {
        engine.module("QtQuick").unwrap().default_version.set(Some((6, 11)));
    }
}

impl Generation {
    pub fn load(setup: &Rc<Setup>, _previous: Option<&Self>) -> Result<Self, Failed> {
        let Setup { launch, logger, .. } = &**setup;
        let file = Path::new(&launch.config_path);
        // Unlike the original, which can only cache copies of the files, this costs nothing worth asking about.
        let cached = !launch.env.is_set("QS_DISABLE_DISK_CACHE");
        let cache = cached
            .then(|| setup.app.cache(launch.env.app_cache().join("units")))
            .filter(|path| setup.app.writable(path));
        let later = Later::new(cache.as_deref(), file);
        let documents =
            Documents::open_with(file, cache, launch.env.clone(), Some(setup.ahead.clone()), Vec::new(), &setup.app);
        let engine = Engine::new(documents.clone());
        let tree = Rc::new(std::cell::OnceCell::<dux_engine::WeakObj>::new());
        let loaded = tree.clone();
        let (files, noted) = (documents.clone(), later.clone());
        let closed = move |e: &Engine| {
            files.remember();
            trim_documents(e, &files);
            noted.note(e);
            #[cfg(feature = "multimedia")]
            dux_multimedia::get_ready(e);
        };
        let done: Vec<Last> = vec![
            Box::new(|e, has_closed| {
                if has_closed && let Some(p) = dux_quick::host::platform(e) {
                    p.rest();
                }
                dux_quick::image::forget_drawings(e);
            }),
            Box::new(|e, _| trim_heap(e)),
        ];
        let rest = Rest::new(tree, !launch.env.is_set("QS_NO_SETTLE_GC"), closed, done);
        let (weak, resting) = (engine.downgrade(), rest.clone());
        let settle: Rc<dyn Fn()> = Rc::new(move || {
            if let Some(e) = weak.upgrade() {
                resting.window_closed(&e);
            }
        });
        Self::equip(setup, &engine, &documents, settle.clone());

        let make = || -> Result<_, Vec<Error>> {
            #[cfg(feature = "native")]
            setup.app.connect_services(&engine)?;
            let making = engine.begin(&url_of(file))?;
            let root = making.root().clone();
            let window = dux_quick::item::is_item(&root).then(|| window_around(&root));
            let made = making.finish().map_err(|e| vec![e])?;
            Ok(window.unwrap_or(made))
        };
        let made = make();
        #[cfg(feature = "native")]
        let made = made.and_then(|root| {
            let layers = crate::native::Layers::prepare(&setup.app, &engine, _previous.map(|g| &g.layers))
                .inspect_err(|_| root.destroy())?;
            Ok((root, layers))
        });
        match made {
            Ok(made) => {
                #[cfg(feature = "native")]
                let (root, layers) = made;
                #[cfg(not(feature = "native"))]
                let root = made;
                _ = loaded.set(root.downgrade());
                #[cfg(feature = "multimedia")]
                dux_multimedia::get_ready(&engine);
                settle();
                let noted = later.clone();
                let checked = documents.clone();
                let note = settle_after(&engine, SETTLE, move |e| noted.opened(e, &checked));
                Ok(Self {
                    engine,
                    documents,
                    root,
                    later,
                    note,
                    rest,
                    #[cfg(feature = "native")]
                    layers,
                })
            }
            Err(all) => {
                let mut message = "Failed to load configuration".to_owned();
                log!(logger, DEFAULT, Critical, "{message}");
                for e in &all {
                    let line = format!("  caused by {}: {}", place(&documents, e), e.message);
                    log!(logger, DEFAULT, Critical, "{line}");
                    message = format!("{message}\n{line}");
                }
                engine.shut_down();
                Err(Failed { message, files: documents.files().clone() })
            }
        }
    }

    fn equip(setup: &Rc<Setup>, engine: &Engine, documents: &Documents, settle: Rc<dyn Fn()>) {
        engine.set_waker(setup.wake.clone());
        engine.set_stack(stack_room());
        let mut host = Host::new(setup.platform.clone());
        host.application.name = "quickshell".into();
        let (major, minor, patch) = dux_services::debuginfo::VERSION;
        host.application.version = format!("{major}.{minor}.{patch}");
        let let_go = settle.clone();
        host.on_large_let_go(move || let_go());
        engine.provide(Rc::new(host));
        let io = setup.launch.env.io().clone();
        let mut labs = dux_qt_labs::LabsConfig::new(setup.launch.env.iter(), &setup.cwd);
        labs.watch = Some(Rc::new(move |path, changed| {
            let watch = io.watch(path, Interest::Names, changed);
            watch.ok().map(|watch| Box::new(watch) as Box<dyn std::any::Any>)
        }));
        engine.provide(Rc::new(labs));
        register_config(engine, &setup.launch.env, &setup.launch.pragmas);
        engine.provide(Rc::new(Self::shell_config(setup, settle)));
        engine.provide(Rc::new(setup.logger.clone()));
        let serving = setup.clone();
        engine.provide(Rc::new(IpcSignalHandler(Rc::new(move |target, signal, value| {
            if let Some(server) = &serving.server {
                server.signal(target, signal, value);
            }
        }))));

        setup.app.install(engine);
        let (logger, shown) = (setup.logger.clone(), documents.clone());
        engine.on_warning(move |e| logger.log(category(e), Level::Warning, describe(&shown, e)));
        let logger = setup.logger.clone();
        engine.on_log(move |level, text| {
            #[cfg(feature = "delegate-profile")]
            crate::delegate_profile::marker(text);
            let level = match level {
                Said::Debug => Level::Debug,
                Said::Info => Level::Info,
                Said::Warning => Level::Warning,
                Said::Error => Level::Critical,
            };
            logger.log(&CONSOLE, level, text);
        });
        let wake = setup.wake.clone();
        engine.on_wake(move || wake());
        let quitting = setup.clone();
        engine.on_quit(move |code| {
            quitting.quit.set(Some(code));
            (quitting.wake)();
        });
    }

    fn shell_config(setup: &Rc<Setup>, settle: Rc<dyn Fn()>) -> ShellConfig {
        let Launch { env, paths, pragmas, config_path, .. } = &setup.launch;
        let instance = paths.instance();
        let text = |path: &Path| path.to_string_lossy().into_owned();
        let reloading = setup.clone();
        ShellConfig {
            env: env.clone(),
            instance_id: instance.instance_id.clone(),
            shell_id: instance.shell_id.clone(),
            app_id: instance.app_id.clone(),
            launch_time: u64::try_from(instance.launch_time.0)
                .ok()
                .map(|ms| SystemTime::UNIX_EPOCH + Duration::from_millis(ms)),
            render_control: pragmas.render_control,
            shell_dir: Path::new(config_path).parent().map(text).unwrap_or_default(),
            paths: Some(setup.clone()),
            working_directory: text(&setup.cwd),
            watch_files: !crate::sandboxed::is_worker(),
            platform: Some(setup.platform.clone()),
            icons: Some(setup.icons.clone()),
            desktop: Some(setup.desktop.clone()),
            reload: Some(Rc::new(move |hard| {
                reloading.reload.set(Some(hard));
                (reloading.wake)();
            })),
            surface_closed: Some(settle),
            inhibit_reload_popup: Cell::new(false),
        }
    }

    pub fn host(&self) -> Rc<Host> {
        self.engine.provided().expect("every generation gets one")
    }

    /// Collects garbage and has ready what the config may need later, until then. Says whether anything is left to do.
    pub fn idle(&self, until: Instant) -> bool {
        if !self.engine.has_incubators() {
            self.documents.started();
        }
        let garbage = self.engine.js().collect_while(|| Instant::now() < until);
        let resting = self.rest.go_on(&self.engine, until, garbage);
        self.later.go_on(&self.engine, &self.documents, until) || garbage || resting
    }

    /// After each turn of the event loop.
    pub fn turned(&self) {
        if self.documents.is_news() {
            (self.note)();
        }
        self.rest.look(&self.engine);
    }

    pub fn end(self) {
        if self.later.started.get() {
            self.later.note(&self.engine);
        }
        #[cfg(feature = "native")]
        drop(self.layers);
        self.root.destroy();
        self.engine.shut_down();
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use dux_services::env::Env;

    #[test]
    fn omarchy_keeps_the_shell_palette_for_unversioned_quick_imports() {
        use std::fs;
        let dir = tempfile::tempdir().unwrap();
        let shell = dir.path().join("shell.qml");
        let colors = dir.path().join("Commons");
        fs::create_dir(&colors).unwrap();
        fs::write(
            colors.join("Color.qml"),
            r#"pragma Singleton
import QtQuick
QtObject { readonly property string marker: "shell" }"#,
        )
        .unwrap();
        for (pragma, version, want) in
            [(true, "", "shell"), (true, " 6.12", "quick"), (false, "", "quick"), (false, " 6.11", "shell")]
        {
            let header = if pragma { "//@ pragma OmarchyLoadPatch" } else { "" };
            let source = format!(
                r#"{header}
import qs.Commons
import QtQuick{version}
QtObject {{ property string picked: Color.marker || "quick" }}"#
            );
            fs::write(&shell, &source).unwrap();
            let env = Env::default();
            let pragmas = dux_services::launch::Pragmas::parse(&source, &env, &Default::default()).unwrap();
            let engine = Engine::new(Documents::open(&shell, None, env.clone(), None));
            register_config(&engine, &env, &pragmas);
            let root = engine.create(&url_of(&shell)).unwrap();
            assert_eq!(root.get_named("picked").unwrap().text().as_ref(), want, "{pragmas:?}");
            root.destroy();
            engine.shut_down();
        }
    }

    #[test]
    fn settling_runs_once_per_burst_without_periodic_wakes() {
        let engine = Engine::new(Documents::open(Path::new("/shell.qml"), None, Env::default(), None));
        let calls = Rc::new(Cell::new(0));
        let count = calls.clone();
        let settle = settle_after(&engine, Duration::ZERO, move |_| count.set(count.get() + 1));
        settle();
        settle();
        engine.poll();
        assert_eq!(calls.get(), 1);
        assert!(engine.next_due().is_none());
        settle();
        engine.poll();
        assert_eq!(calls.get(), 2);
        engine.shut_down();
    }

    #[test]
    fn checks_for_an_open_popup_reach_the_next_idle_linker() {
        use dux_engine::Source;
        use std::{fs, thread};
        let dir = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let shell = dir.path().join("shell.qml");
        let popup = dir.path().join("sub/Popup.qml");
        fs::create_dir(popup.parent().unwrap()).unwrap();
        fs::write(&shell, "import QtQml\nQtObject {}").unwrap();
        fs::write(&popup, "import QtQml\nQtObject { property int x: 42 }").unwrap();
        thread::sleep(crate::known::CERTAIN * 2);
        let docs = || Documents::open(&shell, Some(cache.path().into()), Env::default(), None);
        let later = || Later::new(Some(cache.path()), &shell);
        let d = docs();
        let engine = Engine::new(d.clone());
        let first = later();
        let root = engine.create(&url_of(&shell)).unwrap();
        d.wait();
        d.remember();
        first.note(&engine);
        let place = crate::known::Known::place(cache.path(), &shell);
        let deadline = Instant::now() + Duration::from_secs(3);
        while !place.exists() {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
        }
        let url = url_of(&popup);
        let item = engine.create(&url).unwrap();
        d.wait();
        first.opened(&engine, &d);
        // The validation file is written by the worker.
        let deadline = Instant::now() + Duration::from_secs(3);
        let next = loop {
            let next = docs();
            if next.trusts(&url) {
                break next;
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
        };
        let e = Engine::new(next.clone());
        assert!(!later().go_on(&e, &next, Instant::now() + Duration::from_secs(1)));
        assert!(e.next_due().is_none());
        let made = e.create(&url).unwrap();
        assert!(e.take_planned().is_empty());
        made.destroy();
        e.shut_down();
        item.destroy();
        root.destroy();
        engine.shut_down();
    }

    #[test]
    fn warning_without_source_location() {
        let documents = Documents::open(Path::new("/shell.qml"), None, Env::default(), None);
        assert_eq!(describe(&documents, &Error::new("Process failed to start")), "Process failed to start");
    }

    fn collect_qml(dir: &Path, seen: &mut std::collections::HashSet<PathBuf>, files: &mut Vec<PathBuf>) {
        if !seen.insert(dir.canonicalize().unwrap()) {
            return;
        }
        for entry in dir.read_dir().unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                collect_qml(&path, seen, files);
            } else if path.extension().is_some_and(|e| e == "qml") {
                files.push(path);
            }
        }
    }

    /// `DUX_CONFIG=/path/to/shell.qml cargo test -p dux-qt-runtime every_document -- --ignored --nocapture`
    /// lists what the documents of a config use and the runtime lacks, with how often.
    /// Set DUX_ALL_DOCUMENTS to also check files outside the import graph, e.g. plugins.
    /// Capitalized free names are candidates: an outer context may still provide them.
    #[test]
    #[ignore = "needs a config"]
    fn every_document_loads() {
        let file = PathBuf::from(std::env::var_os("DUX_CONFIG").expect("DUX_CONFIG names a shell.qml"));
        let documents = Documents::open(&file, None, Env::default(), None);
        let engine = Engine::new(documents.clone());
        register(&engine, &Env::default());
        _ = engine.load(&url_of(&file));
        documents.wait();
        let mut wrong: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut files = documents.files().all();
        if std::env::var_os("DUX_ALL_DOCUMENTS").is_some() {
            collect_qml(file.parent().unwrap(), &mut Default::default(), &mut files);
        }
        files.retain(|p| p.extension().is_some_and(|e| e == "qml"));
        files.sort();
        files.dedup();
        println!("Checking {} documents", files.len());
        assert!(!files.is_empty(), "no documents");
        let mut unloaded = 0;
        for path in &files {
            let failed = engine.load(&url_of(path)).err().unwrap_or_default();
            unloaded += usize::from(!failed.is_empty());
            let mistakes = engine.mistakes(&url_of(path));
            for e in if mistakes.is_empty() { failed } else { mistakes } {
                wrong.entry(e.message.clone()).or_default().push(place(&documents, &e));
            }
            let Ok(doc) = engine.doc(&url_of(path)) else { continue };
            let mut checked = std::collections::HashSet::new();
            let unit = doc.unit();
            for (func, f) in (0..unit.function_count() as u32).filter_map(|i| Some((i, unit.outline(i)?))) {
                for free in unit.free_of(func).filter_map(|n| unit.free(n)) {
                    let name = free.name.text();
                    if free.id.is_none()
                        && name.starts_with(char::is_uppercase)
                        && checked.insert(name)
                        && doc.script(name).is_none()
                        && doc.type_ref(name).is_none()
                        && engine.global(name).is_none()
                    {
                        let relative = path.strip_prefix(file.parent().unwrap()).unwrap_or(path);
                        wrong.entry(format!("Unresolved name {name}")).or_default().push(format!(
                            "@{}[{}:{}]",
                            relative.display(),
                            f.pos.line,
                            f.pos.column
                        ));
                    }
                }
            }
        }
        for (message, mut places) in wrong {
            places.sort();
            places.dedup();
            println!("{:4} {message}  {}", places.len(), places[0]);
        }
        assert_eq!(unloaded, 0, "documents don't load");
    }
}
