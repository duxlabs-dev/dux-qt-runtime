//! Runs a config: the event loop between the platform's windows, the engine and other processes.
//!
//! Ported from src/launch/launch.cpp and src/core/rootwrapper.cpp of dux-qt-runtime (LGPL-3.0-only).

use std::cell::{Cell, LazyCell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use dux_scene::{AppEvent, Platform, StyleHints};
use dux_services::cli::LaunchRequest;
use dux_services::env::Env;
use dux_services::icons::IconThemeIndex;
use dux_services::ipc::{Event, Exit, Server};
use dux_services::launch::Launch;
use dux_services::log;
use dux_services::log::{DEFAULT, Logger};
use dux_services::paths::InstanceLock;
use dux_services::qt::time::DateTime;
use dux_shell::{ipc_registry, post_reload, reload_finished};

use crate::ahead::Ahead;
use crate::generation::{Failed, Generation, Setup};
use crate::hands::Hands;
use crate::sandboxed;
use crate::watch::Watch;

const FAILURE: i32 = -1;

struct App {
    setup: Rc<Setup>,
    generation: Option<Generation>,
    watch: Watch,
    /// Clients of `qs kill`, who wait until this process is gone.
    killers: Vec<Exit>,
    #[cfg(feature = "census")]
    census: crate::census::Census,
    ending: bool,
    /// To be answered in the next wake.
    asked: Vec<Event>,
    _lock: Option<InstanceLock>,
    #[cfg(target_os = "linux")]
    daemon: Option<dux_services::cli::Daemon>,
}

pub fn launch(request: LaunchRequest, env: &Env, mut app: crate::App) -> i32 {
    let LaunchRequest { config_path, debug_port, logger, .. } = request;
    allow_many_files();
    dux_engine::ready_thread();
    // What the main thread would wait for while the graphics driver is being loaded, which the platform begins.
    let io = env.io().clone();
    let hands = Hands::new(crate::documents::threads(), move || {
        dux_rune::load_ahead();
        dux_quick::worker::ready();
        // Its thread starts with the first task. Without one, whoever needs it is told.
        _ = io.run(|| {});
    });
    // Before the config can change its own environment through a pragma.
    if let Some(dir) = env.non_empty("DUX_QML_PACKAGE") {
        app.package_dir = crate::documents::real(dir.as_ref()).ok();
        app.package = crate::documents::package::Package::open(dir.as_ref()).map(Arc::new);
        if app.package.is_none() {
            log!(logger, DEFAULT, Debug, "Ignoring incompatible or unreadable QML package {dir}");
        }
    }
    let offscreen = env.get("QT_QPA_PLATFORM").filter(|mode| matches!(*mode, "offscreen" | "headless"));
    let make_platform = || dux_rune::application_platform(env.get("QT_QPA_PLATFORM"));
    let mut platform = None;
    let read = |text: &str| {
        // A window without text waits only for the graphics driver, so that begins here. Otherwise the library for the
        // fonts goes first: the setup takes about as long as that.
        if !crate::ahead::fonts(text) && offscreen.is_none() {
            platform = Some(make_platform());
        }
    };
    let Some(launch) =
        Launch::prepare_with_source(&config_path, DateTime::now(), env, &logger, sandboxed::start_log(), read)
    else {
        return FAILURE;
    };
    if debug_port.is_some() {
        log!(logger, DEFAULT, Warning, "Qt's QML debugger can't connect to this runtime.");
    }

    let worker = sandboxed::is_worker();
    match launch.paths.instance_run_dir() {
        Some(dir) if !worker => logger.init_files(&dir),
        _ => logger.end_files(),
    }
    if app.package.is_none() {
        for path in app.replaced_nowhere() {
            log!(logger, DEFAULT, Warning, "Nothing to replace at {}", path.display());
        }
    }
    #[cfg(target_os = "linux")]
    let _guard = (!worker).then(|| dux_services::crash::install(launch.paths.instance(), env, &logger)).flatten();
    let platform: Rc<dyn Platform> = if let Some(mode) = offscreen {
        let name = if mode == "headless" { "HEADLESS-1" } else { "" };
        let desktop = if env.get("DUX_PROFILE_NO_DRAW") == Some("1") {
            // Profile layout and display list construction without creating a GPU device.
            dux_rune::headless::Desktop::with_screen(
                Rc::new(dux_rune::text::RuneText::new()),
                1.,
                dux_scene::GraphicsApi::Software,
                name,
            )
        } else {
            dux_rune::headless::Desktop::rendered(name)
        };
        let hints = desktop.hints.get();
        desktop.hints.set(StyleHints { drag_distance: Some(dux_rune::DRAG_DISTANCE), ..hints });
        desktop
    } else {
        platform.unwrap_or_else(make_platform)
    };
    platform.set_app_id(&launch.pragmas.app_id);
    let lock = if worker { None } else { launch.paths.create_lock() };
    let wake = platform.waker();
    let mut theme = launch.pragmas.icon_theme.as_str();
    // Linux sessions without a desktop theme (including nested Wayland)
    // still have a platform fallback. IconLookup falls back to hicolor
    // if Adwaita itself is absent.
    if cfg!(target_os = "linux") && theme.is_empty() {
        theme = "Adwaita";
    }
    let icons = IconThemeIndex::start(&launch.env, theme, &logger, wake.clone()).of_build(env!("DUX_BUILD"));
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    let icons = icons.trim_with(crate::heap::trim);
    let watch = Watch::new(launch.env.io(), wake.clone(), &logger);
    // Reading them takes a while, and many configs never ask.
    let ahead = Arc::new(Ahead::new(&launch.env, &logger, wake.clone(), hands));
    let entries = ahead.clone();
    let desktop = LazyCell::new(Box::new(move || RefCell::new(entries.take())) as Box<dyn FnOnce() -> _>);
    #[cfg(feature = "census")]
    let census = crate::census::Census::listen(&launch.env, wake.clone());
    let setup = Setup {
        app,
        icons: Rc::new(RefCell::new(icons)),
        desktop: Rc::new(desktop),
        ahead,
        cwd: std::env::current_dir().unwrap_or_default(),
        server: if worker { None } else { listen(&launch, &logger, wake.clone()) },
        launch,
        logger: logger.clone(),
        wake,
        platform: platform.clone(),
        quit: Cell::new(None),
        reload: Cell::new(None),
    };
    let app = App {
        setup: Rc::new(setup),
        generation: None,
        watch,
        killers: Vec::new(),
        #[cfg(feature = "census")]
        census,
        ending: false,
        asked: Vec::new(),
        _lock: lock,
        #[cfg(target_os = "linux")]
        daemon: request.daemon,
    };
    #[cfg(all(feature = "scroll-replay", target_os = "linux"))]
    if crate::replay::enabled() {
        let Some(desktop) = platform.as_any().downcast_ref::<dux_rune::headless::Desktop>() else {
            eprintln!("scroll needs a headless desktop");
            return FAILURE;
        };
        let mut app = app;
        let result = crate::replay::play(desktop, &mut app, |app| app.generation.as_ref().map(|g| g.engine.next_id()));
        app.end(if result.is_ok() { 0 } else { FAILURE });
        return result.map_or_else(
            |e| {
                eprintln!("scroll: {e}");
                FAILURE
            },
            |_| 0,
        );
    }
    platform.run(Box::new(app))
}

/// Each file watched takes a descriptor on macOS, and programs there start with few.
fn allow_many_files() {
    #[cfg(unix)]
    {
        use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
        let Rlimit { current, maximum } = getrlimit(Resource::Nofile);
        // macOS refuses more than OPEN_MAX even when it says there is no limit.
        let wanted = maximum.unwrap_or(u64::MAX).min(10240);
        if current.is_some_and(|n| n < wanted) {
            _ = setrlimit(Resource::Nofile, Rlimit { current: Some(wanted), maximum });
        }
    }
}

fn listen(launch: &Launch, logger: &Logger, wake: dux_services::Waker) -> Option<Server> {
    let path = launch.paths.runtime()?.ipc_path(&launch.paths.instance().instance_id);
    match Server::start(&path, launch.env.io(), logger, wake) {
        Ok(server) => Some(server),
        Err(e) => {
            log!(logger, DEFAULT, Critical, "Could not start the IPC server: {e}");
            None
        }
    }
}

impl App {
    /// A hard reload keeps nothing of the old config: no windows, no `PersistentProperties`.
    fn load(&mut self, hard: bool) {
        let logger = &self.setup.logger;
        let reloading = self.generation.is_some();
        if let Some(old) = &self.generation {
            old.documents.stop_compiling();
            log!(logger, DEFAULT, Info, "Reloading configuration...");
        }
        let previous = self.generation.as_ref().filter(|_| !hard);
        let loaded = Generation::load(&self.setup, previous);
        self.setup.ahead.hands.enough();
        match loaded {
            Ok(new) => {
                #[cfg(feature = "native")]
                let extra = new.layers.roots(previous.map(|g| &g.layers));
                #[cfg(not(feature = "native"))]
                let extra = [];
                dux_shell::hand_over(&new.root, previous.map(|g| &g.root), extra);
                // Nothing of the new one starts beside the old one, also after a hard reload.
                match self.generation.take() {
                    Some(old) => old.end(),
                    None => post_reload(&new.engine),
                }
                #[cfg(feature = "native")]
                new.layers.show();
                post_reload(&new.engine);
                let (category, level) = sandboxed::start_log();
                logger.log(category, level, "Configuration Loaded");
                if reloading {
                    reload_finished(&new.engine, Ok(()));
                }
                self.generation = Some(new);
                // Files of a plugin change with the plugin, which the shell starts again.
                if !sandboxed::is_worker() {
                    self.watch.look();
                }
                if !reloading {
                    sandboxed::ready();
                }
            }
            Err(Failed { message, .. }) if !reloading => {
                sandboxed::failed(&message);
                self.end(FAILURE);
            }
            Err(Failed { message, files }) => {
                if let Some(running) = &self.generation {
                    reload_finished(&running.engine, Err(&message));
                    self.watch.add(files, running.documents.files().clone());
                }
            }
        }
    }

    fn end(&mut self, code: i32) {
        if std::mem::replace(&mut self.ending, true) {
            return;
        }
        if let Some(generation) = self.generation.take() {
            generation.end();
        }
        dux_shell::finish_saves();
        self.setup.platform.exit(code);
    }

    fn answer(&mut self) {
        for event in std::mem::take(&mut self.asked) {
            match event {
                Event::Request(request) => match &self.generation {
                    Some(generation) => request.answer(Some(&mut ipc_registry(&generation.engine))),
                    None => request.answer(None),
                },
                Event::Exit(exit) => {
                    self.killers.push(exit);
                    self.end(0);
                }
            }
        }
    }

    fn reload_if_changed(&mut self) {
        let Some(generation) = &self.generation else { return };
        if self.watch.changed(generation.documents.files()) {
            self.load(false);
        }
    }
}

impl dux_scene::App for App {
    fn start(&mut self) {
        self.load(true);
        #[cfg(target_os = "linux")]
        if let Some(daemon) = self.daemon.take() {
            _ = daemon.ready(if self.ending { FAILURE } else { 0 });
        }
    }

    fn collect(&mut self) -> bool {
        self.asked.extend(self.setup.server.iter().flat_map(Server::drain));
        !self.asked.is_empty()
    }

    fn wake(&mut self) {
        if let Some(generation) = &self.generation {
            // A zero timer may queue another one to settle a selection. Give short
            // chains a chance to finish before painting intermediate frames. Keep
            // each turn distinct and yield to input even for a repeating zero timer.
            let start = Instant::now();
            for _ in 0..4 {
                #[cfg(all(feature = "scroll-replay", target_os = "linux"))]
                crate::replay::poll();
                generation.engine.poll_events();
                // During replay the next scripted wake handles deferred work.
                #[cfg(all(feature = "scroll-replay", target_os = "linux"))]
                if crate::replay::monotonic_ns() != 0 {
                    break;
                }
                if !generation.engine.has_deferred()
                    || self.setup.quit.get().is_some()
                    || self.setup.reload.get().is_some()
                    || start.elapsed() >= std::time::Duration::from_millis(8)
                {
                    break;
                }
            }
            generation.turned();
            #[cfg(feature = "census")]
            self.census.answer(&generation.engine, &|| self.setup.platform.lose_gpu());
        }
        self.answer();
        self.reload_if_changed();
        if let Some(hard) = self.setup.reload.take() {
            self.load(hard);
        }
        if let Some(code) = self.setup.quit.take() {
            self.end(code);
        }
        // The answers and a reload ran code after the turn, and not every platform calls `idle` before it sleeps.
        if let Some(generation) = &self.generation {
            generation.engine.js().forget_texts();
        }
    }

    fn settled(&self) -> bool {
        !self.generation.as_ref().is_some_and(|g| g.engine.has_deferred())
    }

    fn deadline(&self) -> Option<Instant> {
        self.generation.as_ref()?.engine.event_deadline()
    }

    fn has_incubators(&self) -> bool {
        self.generation.as_ref().is_some_and(|g| g.engine.has_incubators())
    }

    fn incubate_until(&mut self, deadline: Instant) {
        if let Some(g) = &self.generation {
            g.engine.incubate_until(deadline);
            // A completion may have requested a reload or quit.
            if self.setup.reload.get().is_some() || self.setup.quit.get().is_some() {
                self.wake();
            }
        }
    }

    fn idle(&mut self, until: Instant) -> bool {
        self.generation.as_ref().is_some_and(|g| g.idle(until))
    }

    fn event(&mut self, event: AppEvent) {
        crate::capi::tell(&event, || self.setup.platform.dark_mode());
        let Some(host) = self.generation.as_ref().map(Generation::host) else {
            if event == AppEvent::QuitRequested {
                self.end(0);
            }
            return;
        };
        host.tell(&event);
        #[cfg(feature = "native")]
        if event == AppEvent::ScreensChanged
            && let Some(g) = &mut self.generation
        {
            g.layers.screens_changed(&self.setup.app, &g.engine);
        }
        // A window that stays keeps the application, as in Qt.
        if event == AppEvent::QuitRequested && host.close_windows() {
            self.end(0);
        }
    }
}
