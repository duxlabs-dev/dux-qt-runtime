// Ported from dux-qt-runtime (LGPL-3.0-only).
use dux_engine::coerce::{arg, values};
use dux_engine::{Engine, Error, Native, Obj, ObjList, Slot, Value, class};
use dux_services::{
    env::Env,
    icons::{self, IconThemeIndex},
    paths::ShellPaths,
    qt::time::DateTime,
    spring,
};
use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::Rc,
    time::SystemTime,
};
mod clock;
mod icon;
mod kirigami;
mod syntax;
pub use icon::has as has_icon;
mod panel;
mod region;
mod reload;
mod retainable;
mod sandbox;
mod services;
#[cfg(target_os = "linux")]
use services::notifications;
use services::tray;
#[cfg(target_os = "linux")]
mod variant;
mod wayland;
mod wayland_clients;
mod widgets;
mod window;
#[cfg(all(unix, not(target_vendor = "apple")))]
mod xkb;
pub use reload::{hand_over, post_reload, reload, reload_with_roots};
pub use services::{hyprland, reload_finished};
pub use window::{HostedWindow, window_around};
mod ipc;
mod lock;
pub use ipc::{IpcSignalHandler, ipc_registry};
#[cfg_attr(not(unix), path = "child_threads.rs")]
mod child;
// Its tests run here too.
#[cfg(all(test, unix))]
#[allow(dead_code)]
mod child_threads;
#[cfg_attr(windows, path = "link_windows.rs")]
mod link;
mod polkit;
mod process;
mod socket;
pub const QT_VERSION: (i32, i32) = (6, 12);
mod desktop;
mod events;
mod file;
pub use file::finish_saves;
mod geometry;
mod json;
mod models;
#[cfg(test)]
mod tests;
// What the tests in `tests/` share is used by some in here too.
#[cfg(all(test, target_os = "linux"))]
extern crate self as dux_shell;

/// Read when the first config asks for them.
pub type LazyEntries = Rc<
    std::cell::LazyCell<
        RefCell<dux_services::desktop::DesktopEntries>,
        Box<dyn FnOnce() -> RefCell<dux_services::desktop::DesktopEntries>>,
    >,
>;
/// Install with Engine::provide before creating the shell.
#[derive(Default)]
pub struct ShellConfig {
    pub env: Env,
    pub instance_id: String,
    pub shell_id: String,
    pub app_id: String,
    pub launch_time: Option<SystemTime>,
    pub render_control: bool,
    pub shell_dir: String,
    pub paths: Option<Rc<dyn AsRef<ShellPaths>>>,
    pub working_directory: String,
    pub watch_files: bool,
    pub platform: Option<Rc<dyn dux_scene::Platform>>,
    pub icons: Option<Rc<RefCell<IconThemeIndex>>>,
    pub desktop: Option<LazyEntries>,
    pub reload: Option<Rc<dyn Fn(bool)>>,
    pub surface_closed: Option<Rc<dyn Fn()>>,
    pub inhibit_reload_popup: Cell<bool>,
}

pub fn register(e: &Engine) {
    dux_quick::settling::hold(e);
    e.register(
        "Quickshell",
        &["QtQml"],
        &[
            ("Quickshell", &GLOBAL),
            ("ShellScreen", &SCREEN),
            ("ShellRoot", &ROOT),
            ("Singleton", &SINGLETON),
            ("Scope", &SCOPE),
            ("Reloadable", &RELOADABLE),
            ("PersistentProperties", &PERSIST),
            ("QuickshellSettings", &SETTINGS),
        ],
    );
    clock::register(e);
    retainable::register(e);
    wayland::register(e);
    wayland_clients::register(e);
    lock::register(e);
    window::register(e);
    panel::register(e);
    widgets::register(e);
    #[cfg(all(unix, not(target_vendor = "apple")))]
    xkb::register(e);
    kirigami::register(e);
    syntax::register(e);
    ipc::register(e);
    socket::register(e);
    polkit::register(e);
    process::register(e);
    file::register(e);
    desktop::register(e);
    geometry::register(e);
    models::register(e);
    services::register(e);
    sandbox::register(e);
}

/// Asks for a token for the application that `done` turns to, which lets it take the focus from here.
pub(crate) fn activation_token(e: &Engine, done: impl FnOnce(Option<String>) + 'static) {
    match dux_quick::host::platform(e) {
        Some(platform) => platform.activation_token(Box::new(done)),
        None => done(None),
    }
}
/// The callback gets an empty string when there is no token to be had.
fn request_activation_token(o: &Obj, a: &[Value]) -> Result<Value, Error> {
    let callback = arg(a, 0);
    if !o.engine().js().is_function(&callback) {
        return Err(Error::new("TypeError: requestActivationToken: argument must be a function"));
    }
    let weak = o.downgrade();
    activation_token(o.engine(), move |token| {
        let Some(o) = weak.upgrade().filter(|o| !o.is_ending()) else { return };
        o.engine().run(&callback, &Value::Undefined, &[token.unwrap_or_default().into()]);
    });
    Ok(Value::Undefined)
}
fn config(o: &Obj) -> Rc<ShellConfig> {
    o.engine().provided_or(ShellConfig::default)
}
/// What a shell asks of the compositor. `None` without a platform, or on one that has no such thing.
fn compositor(o: &Obj) -> Option<Rc<dyn dux_scene::Desktop>> {
    config(o).platform.as_ref()?.desktop()
}
fn screens(e: &Engine) -> Vec<Obj> {
    let Ok(g) = e.singleton(&e.native_type(&GLOBAL)) else { return vec![] };
    values(&g, &g.get(global::SCREENS)).iter().filter_map(Value::as_object).collect()
}
/// Has `f` run whenever screens came or went, for as long as `o` lives.
fn on_screens(o: &Obj, f: fn(&Obj)) {
    let e = o.engine();
    let Ok(g) = e.singleton(&e.native_type(&GLOBAL)) else { return };
    let weak = o.downgrade();
    g.on(dux_engine::SigId::changed(global::SCREENS), move |_, _| {
        if let Some(o) = weak.upgrade().filter(|o| !o.is_ending()) {
            f(&o)
        }
    });
}
fn screen_id(screen: &Obj) -> Option<u64> {
    Some(screen.state::<ScreenId>()?.0.get())
}
/// The screens with these ids, in that order.
fn screens_with(e: &Engine, ids: &[u64]) -> Vec<Obj> {
    let all = screens(e);
    ids.iter().filter_map(|id| all.iter().find(|s| screen_id(s) == Some(*id)).cloned()).collect()
}

class! {
    RELOADABLE "Reloadable": dux_engine::builtin::QT_OBJECT, mod reloadable {
        qt: "Reloadable";
        kind: Kind::Abstract("base class");
        props {
            ID "reloadableId": Ty::String;
        }
    }
}
class! {
    SCOPE "Scope": RELOADABLE, mod scope {
        qt: "ReloadPropagator";
        default: "children";
        props {
            CHILDREN "children": Ty::List("");
        }
    }
}
class! {
    SINGLETON "Singleton": SCOPE, mod singleton {
        qt: "Singleton";
        state: |_| Rc::new(reload::Singleton);
    }
}
class! {
    ROOT "ShellRoot": SCOPE, mod root {
        qt: "ShellRoot";
        props {
            SETTINGS "settings": Ty::Group(&SETTINGS), flag::CONSTANT;
        }
    }
}
class! {
    SETTINGS "QuickshellSettings", mod settings {
        qt: "QuickshellSettings";
        state: |_| Rc::new(Settings);
        props {
            DIR "workingDirectory": Ty::String;
            WATCH "watchFiles": Ty::Bool;
        }
        signals {
            CLOSED "lastWindowClosed";
        }
    }
}
struct Settings;
impl Native for Settings {
    fn begin(&self, o: &Obj) {
        let e = o.engine();
        if let Ok(g) = e.singleton(&e.native_type(&GLOBAL)) {
            for (a, b) in [(settings::DIR, global::DIR), (settings::WATCH, global::WATCH)] {
                o.set(a, g.get(b));
                let weak = o.downgrade();
                g.on(dux_engine::SigId::changed(b), move |g, _| {
                    if let Some(o) = weak.upgrade() {
                        o.set(a, g.get(b))
                    }
                });
                let weak = g.downgrade();
                o.on(dux_engine::SigId::changed(a), move |o, _| {
                    if let Some(g) = weak.upgrade() {
                        g.set(b, o.get(a))
                    }
                });
            }
            let weak = o.downgrade();
            g.on(global::CLOSED, move |_, _| {
                if let Some(o) = weak.upgrade() {
                    o.emit(settings::CLOSED, &[]);
                }
            });
        }
    }
}
class! {
    PERSIST "PersistentProperties": RELOADABLE, mod persist {
        qt: "PersistentProperties";
        state: |_| Rc::new(reload::Persistent(Cell::new(false)));
        signals {
            LOADED "loaded";
            RELOADED "reloaded";
        }
    }
}
class! {
    SCREEN "ShellScreen", mod screen {
        qt: "QuickshellScreenInfo";
        kind: Kind::Abstract("from Quickshell.screens");
        state: |_| Rc::new(ScreenId::default());
        props {
            NAME "name": Ty::String, flag::CONSTANT;
            MODEL "model": Ty::String, flag::CONSTANT;
            SERIAL "serialNumber": Ty::String, flag::CONSTANT;
            X "x": Ty::Int, flag::READONLY;
            Y "y": Ty::Int, flag::READONLY;
            W "width": Ty::Int, flag::READONLY;
            H "height": Ty::Int, flag::READONLY;
            PHYSICAL "physicalPixelDensity": Ty::Real, flag::READONLY;
            LOGICAL "logicalPixelDensity": Ty::Real, flag::READONLY;
            SCALE "devicePixelRatio": Ty::Real, flag::READONLY;
            ORIENTATION "orientation": Ty::Int, flag::READONLY;
            PRIMARY "primaryOrientation": Ty::Int, flag::READONLY;
        }
        signals {
            GEOMETRY "geometryChanged";
            DESTROYED "screenDestroyed";
        }
        methods {
            "toString" => |o, _| Ok(o.get(screen::NAME));
        }
    }
}
class! {
    GLOBAL "Quickshell", mod global {
        qt: "QuickshellGlobal";
        kind: Kind::Singleton;
        state: |_| Rc::new(Global::default());
        props {
            PID "processId": Ty::Int, flag::CONSTANT;
            INSTANCE "instanceId": Ty::String, flag::CONSTANT;
            SHELL "shellId": Ty::String, flag::CONSTANT;
            APP "appId": Ty::String, flag::CONSTANT;
            LAUNCH "launchTime": Ty::Date, flag::CONSTANT;
            CONTROL "renderControl": Ty::Bool, flag::CONSTANT;
            SCREENS "screens": Ty::List("ShellScreen"), flag::READONLY;
            BASE "shellDir": Ty::String, flag::CONSTANT;
            CONFIG "configDir": Ty::String, flag::CONSTANT;
            ROOT "shellRoot": Ty::String, flag::CONSTANT;
            DIR "workingDirectory": Ty::String;
            WATCH "watchFiles": Ty::Bool;
            THEME "iconTheme": Ty::String;
            REV "iconThemeRevision": Ty::Int, flag::READONLY;
            INDEX "iconIndexRevision": Ty::Int, flag::READONLY;
            CLIP "clipboardText": Ty::String, flag::COMPUTED;
            DATA "dataDir": Ty::String, flag::CONSTANT | flag::COMPUTED;
            STATE "stateDir": Ty::String, flag::CONSTANT | flag::COMPUTED;
            CACHE "cacheDir": Ty::String, flag::CONSTANT | flag::COMPUTED;
        }
        signals {
            CLOSED "lastWindowClosed";
            DONE "reloadCompleted";
            FAILED "reloadFailed"("errorString");
        }
        methods {
            "env" => |o, a| Ok(config(o).env.get(&arg(a, 0).text()).map_or(Value::Null, Value::str));
            "reload" => |o, a| {
                if let Some(f) = &config(o).reload {
                    f(arg(a, 0).truthy())
                } else {
                    o.warn("reload unavailable")
                }
                Ok(Value::Undefined)
            };
            "inhibitReloadPopup" => |o, _| {
                config(o).inhibit_reload_popup.set(true);
                Ok(Value::Undefined)
            };
            "shellPath" => |o, a| path(o, global::BASE, a);
            "configPath" => |o, a| path(o, global::BASE, a);
            "dataPath" => |o, a| path(o, global::DATA, a);
            "statePath" => |o, a| path(o, global::STATE, a);
            "cachePath" => |o, a| path(o, global::CACHE, a);
            "iconPath" => |o, a| {
                let icon = arg(a, 0).text();
                if matches!(a.get(1), Some(Value::Bool(true))) && !icon::has(o.engine(), &icon) {
                    return Ok("".into());
                }
                Ok(icons::icon_url(&icon, "", a.get(1).and_then(Value::as_str).map_or("", AsRef::as_ref)).into())
            };
            "iconFile" => |o, a| Ok(icon_file(o, &arg(a, 0).text()).into());
            "hasThemeIcon" => |o, a| Ok(icon::has(o.engine(), &arg(a, 0).text()).into());
            "frameDelta" => |_, a| Ok(arg(a, 0).number().into());
            "springCoefficients" => |_, a| coeff(a);
            "springFrameCoefficients" => |_, a| coeff(a);
            "hasVersion" => |o, a| {
                let features = values(o, &arg(a, 2));
                Ok(dux_services::debuginfo::has_version(
                    arg(a, 0).number() as i32,
                    arg(a, 1).number() as i32,
                    &features.iter().filter_map(Value::as_str).map(AsRef::as_ref).collect::<Vec<_>>(),
                )
                .into())
            };
            "hasQtVersion" => |_, a| Ok(((arg(a, 0).number() as i32, arg(a, 1).number() as i32) <= QT_VERSION).into());
            "execDetached" => process::exec_detached;
            "requestActivationToken" => request_activation_token;
            "createStringMap" => |o, _| {
                let map = Obj::of(o.engine(), &MAP);
                map.set_script_owned(true);
                Ok(map.into())
            };
        }
    }
}
fn path(o: &Obj, s: Slot, a: &[Value]) -> Result<Value, Error> {
    Ok(format!("{}/{}", o.string(s), arg(a, 0).text()).into())
}
fn icon_file(o: &Obj, name: &str) -> String {
    desktop::follow_for_icons(o.engine());
    // A binding that only asks for a file would keep the answer from before the index.
    o.get(global::INDEX);
    o.engine().track(o, global::INDEX);
    config(o).icons.as_ref().and_then(|i| i.borrow_mut().file(name)).unwrap_or_default()
}
fn coeff(a: &[Value]) -> Result<Value, Error> {
    let [k, d, m, t] = std::array::from_fn(|i| arg(a, i).number());
    Ok(spring::spring_coefficients(k, d, m, t).map(Value::from).to_vec().into())
}

#[derive(Default)]
struct Global {
    data: OnceCell<Value>,
    state: OnceCell<Value>,
    cache: OnceCell<Value>,
    /// The text on the clipboard, once something read it.
    copied: RefCell<Option<Value>>,
}
impl Native for Global {
    fn read(&self, o: &Obj, slot: Slot) -> Value {
        // Resolving an unused directory can fail on a read-only home.
        let c = config(o);
        let directory = |resolve: fn(&ShellPaths) -> std::path::PathBuf| match c.paths.as_deref() {
            Some(paths) => Value::str(resolve(paths.as_ref()).to_string_lossy().as_ref()),
            None => Value::str(""),
        };
        match slot {
            global::DATA => self.data.get_or_init(|| directory(ShellPaths::shell_data_dir)),
            global::STATE => self.state.get_or_init(|| directory(ShellPaths::shell_state_dir)),
            global::CACHE => self.cache.get_or_init(|| directory(ShellPaths::shell_cache_dir)),
            // Another program has to answer, and one that hangs holds the reader up. On macOS the desktop only answers
            // once the system has let this one in.
            global::CLIP => {
                let text = || {
                    let from = c.platform.as_ref().map(|p| p.clipboard(dux_scene::ClipboardKind::Clipboard));
                    Value::str(from.map_or_else(String::new, |f| dux_quick::field::clipboard_text(&*f)))
                };
                return self.copied.borrow_mut().get_or_insert_with(text).clone();
            }
            _ => return Value::Undefined,
        }
        .clone()
    }
    fn begin(&self, o: &Obj) {
        use global::*;
        let c = config(o);
        for (s, v) in [
            (INSTANCE, &c.instance_id),
            (SHELL, &c.shell_id),
            (APP, &c.app_id),
            (BASE, &c.shell_dir),
            (CONFIG, &c.shell_dir),
            (ROOT, &c.shell_dir),
            (DIR, &c.working_directory),
        ] {
            o.set_quiet(s, v.as_str())
        }
        o.set_quiet(PID, std::process::id());
        o.set_quiet(WATCH, c.watch_files);
        o.set_quiet(CONTROL, c.render_control);
        let launched = DateTime::from(c.launch_time.unwrap_or_else(SystemTime::now));
        o.set_quiet(LAUNCH, Value::Date(launched.0.max(0) as f64));
        if let Some(i) = &c.icons {
            let i = i.borrow();
            o.set_quiet(THEME, i.theme());
            o.set_quiet(REV, i.theme_revision());
        }
        icon::install(o.engine(), &c.env, &o.string(THEME), c.platform.as_deref());
        if let Some(p) = &c.platform {
            // X11 tells of changes only once the clipboard was asked for. This doesn't read it.
            p.clipboard(dux_scene::ClipboardKind::Clipboard);
            let (weak, p) = (o.downgrade(), Rc::downgrade(p));
            o.delay(SCREENS, move || {
                if let (Some(o), Some(p)) = (weak.upgrade(), p.upgrade()) {
                    let all = update_screens(&o, &mut Vec::new(), p.screens());
                    o.set_quiet(SCREENS, Value::List(ObjList::detached(all)))
                }
            });
        }
        if let Some(host) = o.engine().provided::<dux_quick::host::Host>() {
            let weak = o.downgrade();
            host.on_last_closed(move || {
                if let Some(o) = weak.upgrade() {
                    o.emit(CLOSED, &[]);
                }
            });
            let weak = o.downgrade();
            host.on_event(move |event| {
                use dux_scene::AppEvent;
                let Some(o) = weak.upgrade() else { return };
                let Some(p) = &config(&o).platform else { return };
                match event {
                    AppEvent::ScreensChanged => sync_screens(&o, p.screens()),
                    // Pictures made from here on take the new look.
                    AppEvent::ColorSchemeChanged => {
                        icon::install(o.engine(), &config(&o).env, &o.string(THEME), Some(&**p));
                    }
                    AppEvent::ClipboardChanged => {
                        o.state::<Self>().expect("it has its state").copied.take();
                        o.announce(CLIP)
                    }
                    _ => {}
                }
            });
        }
        if c.icons.is_some() {
            o.engine().on_poll(poll_icons)
        }
    }
    fn complete(&self, o: &Obj) {
        // Most programs that set a theme never ask for its files, so the first reader or handler starts the index. Not
        // before this, as completion makes all that is delayed.
        if let Some(i) = &config(o).icons {
            let (weak, i) = (o.downgrade(), i.clone());
            o.delay(global::INDEX, move || {
                i.borrow_mut().watch();
                if let Some(o) = weak.upgrade() {
                    o.set_quiet(global::INDEX, i.borrow().revision())
                }
            });
        }
    }
    // Written without a look at what another program has there. What was copied before can be copied again.
    dux_engine::filter_slots!(|self, o, s, v| {
        global::CLIP => {
            self.copied.replace(Some(v.clone()));
            if let Some(p) = &config(o).platform {
                p.clipboard(dux_scene::ClipboardKind::Clipboard).set_text(&v.text())
            }
            o.announce(s);
            return None;
        }
    });
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if matches!(s, global::THEME | global::INDEX) {
            let c = config(o);
            icon::install(o.engine(), &c.env, &o.string(global::THEME), c.platform.as_deref());
        }
        if s == global::THEME
            && let Some(i) = &config(o).icons
        {
            i.borrow_mut().set_theme(&o.string(s));
            let rev = i.borrow().theme_revision();
            o.set(global::REV, rev)
        }
    }
}

#[derive(Default)]
struct Map(RefCell<std::collections::BTreeMap<Rc<str>, Value>>);
impl Native for Map {}
fn map(o: &Obj) -> &Map {
    o.state().unwrap()
}
class! {
    MAP "StringMap", mod string_map {
        state: |_| Rc::new(Map::default());
        methods {
            "get" => |o, a| Ok(map(o).0.borrow().get(&arg(a, 0).text()).cloned().unwrap_or_default());
            "has" => |o, a| Ok(map(o).0.borrow().contains_key(&arg(a, 0).text()).into());
            "set" => |o, a| {
                map(o).0.borrow_mut().insert(arg(a, 0).text(), arg(a, 1));
                Ok(Value::Undefined)
            };
            "keys" => |o, _| Ok(map(o).0.borrow().keys().cloned().map(Value::from).collect::<Vec<_>>().into());
            "clear" => |o, _| {
                map(o).0.borrow_mut().clear();
                Ok(Value::Undefined)
            };
        }
    }
}

#[derive(Default)]
struct ScreenId(Cell<u64>);
impl Native for ScreenId {
    fn printed(&self, o: &Obj) -> Option<String> {
        let (id, name) = (o.id(), o.get(screen::NAME));
        Some(format!("{}(0x{id:x}, screen=QScreen(0x{:x}, name=\"{name}\"))", o.ty().class.qt_name(), self.0.get()))
    }
}
fn sync_screens(o: &Obj, screens: Vec<dux_scene::Screen>) {
    let mut old = o.objects(global::SCREENS);
    let next = update_screens(o, &mut old, screens);
    o.set(global::SCREENS, Value::List(ObjList::detached(next)));
    for a in old {
        a.emit(screen::DESTROYED, &[]);
        a.destroy_later()
    }
}
/// The object of each screen. Leaves those in `old` that have gone.
fn update_screens(o: &Obj, old: &mut Vec<Obj>, screens: Vec<dux_scene::Screen>) -> Vec<Obj> {
    use screen::*;
    let mut next = Vec::new();
    for s in screens {
        let existing = old.iter().position(|a| a.state::<ScreenId>().unwrap().0.get() == s.id);
        let a = if let Some(i) = existing {
            old.remove(i)
        } else {
            let a = services::child(o, &SCREEN);
            a.state::<ScreenId>().unwrap().0.set(s.id);
            a.set(NAME, s.name);
            a.set(MODEL, s.model);
            a.set(SERIAL, s.serial);
            a
        };
        let r = s.geometry;
        let changed = [X, Y, W, H].map(|i| a.num(i)) != [r.x, r.y, r.w, r.h];
        a.set_together(&[
            (X, r.x.into()),
            (Y, r.y.into()),
            (W, r.w.into()),
            (H, r.h.into()),
            (SCALE, s.scale.into()),
            (LOGICAL, (dux_engine::valuetype::logical_dpi() / 25.4).into()),
            (PHYSICAL, (r.w / s.physical_mm.w.max(1.)).into()),
            (ORIENTATION, s.orientation.into()),
            (PRIMARY, if r.w >= r.h { 2.into() } else { 1.into() }),
        ]);
        if changed {
            a.emit(GEOMETRY, &[])
        }
        next.push(a);
    }
    next
}
fn poll_icons(e: &Engine) {
    let Some(c) = e.provided::<ShellConfig>() else { return };
    let Some(i) = &c.icons else { return };
    let changed = i.borrow_mut().drain().count() > 0;
    if changed && let Ok(o) = e.singleton(&e.native_type(&GLOBAL)) {
        let (theme, rev, index) = {
            let i = i.borrow();
            (i.theme().to_string(), i.theme_revision(), i.revision())
        };
        e.later(move || {
            o.set_together(&[(global::THEME, theme.into()), (global::REV, rev.into()), (global::INDEX, index.into())])
        })
    }
}
