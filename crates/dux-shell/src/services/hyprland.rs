// Ported from src/wayland/hyprland of dux-qt-runtime (LGPL-3.0-only).
use super::*;
use crate::{compositor, window};
use dux_engine::{SigId, WeakObj};
use dux_scene::FocusGrab;

pub(super) fn register(e: &Engine) {
    e.register(
        "Quickshell.Hyprland",
        &[],
        &[
            ("Hyprland", &HYPRLAND),
            ("HyprlandMonitor", &HYPRLAND_MONITOR),
            ("HyprlandWorkspace", &HYPRLAND_WORKSPACE),
            ("HyprlandToplevel", &HYPRLAND_TOPLEVEL),
            ("HyprlandEvent", &HYPRLAND_EVENT),
            ("GlobalShortcut", &GLOBAL_SHORTCUT),
            ("HyprlandFocusGrab", &HYPRLAND_FOCUS_GRAB),
            ("HyprlandWindow", &HYPRLAND_WINDOW),
            ("HyprlandWorkspaceType", &HYPRLAND_WORKSPACE_TYPE),
        ],
    );
}

class! {
    HYPRLAND "Hyprland", mod manager {
        qt: "qs::hyprland::ipc::HyprlandIpcQml";
        kind: Kind::Singleton;
        state: |_| Rc::new(Root);
        props {
            USING_LUA "usingLua": Ty::Bool, flag::READONLY;
            REQUEST_SOCKET_PATH "requestSocketPath": Ty::String, flag::READONLY;
            EVENT_SOCKET_PATH "eventSocketPath": Ty::String, flag::READONLY;
            FOCUSED_MONITOR "focusedMonitor": Ty::Object("HyprlandMonitor"), flag::READONLY;
            FOCUSED_WORKSPACE "focusedWorkspace": Ty::Object("HyprlandWorkspace"), flag::READONLY;
            ACTIVE_TOPLEVEL "activeToplevel": Ty::Object("HyprlandToplevel"), flag::READONLY;
            MONITORS "monitors": Ty::Object("ObjectModel"), flag::READONLY;
            WORKSPACES "workspaces": Ty::Object("ObjectModel"), flag::READONLY;
            TOPLEVELS "toplevels": Ty::Object("ObjectModel"), flag::READONLY;
        }
        signals {
            RAW_EVENT "rawEvent"("event");
        }
        methods {
            "dispatch" => |o, a| command!(o, a, api::Hyprland, |s| {
                s.dispatch(&arg(a, 0).text());
            });
            "monitorFor" => |o, a| monitor_for(o, a, manager::MONITORS);
            "refreshMonitors" => |o, a| command!(o, a, api::Hyprland, |s| {
                s.refresh_monitors();
            });
            "refreshWorkspaces" => |o, a| command!(o, a, api::Hyprland, |s| {
                s.refresh_workspaces();
            });
            "refreshToplevels" => |o, a| command!(o, a, api::Hyprland, |s| {
                s.refresh_toplevels();
            });
        }
    }
}

class! {
    HYPRLAND_MONITOR "HyprlandMonitor", mod hyprland_monitor {
        qt: "qs::hyprland::ipc::HyprlandMonitor";
        kind: Kind::Abstract("provided by the service");
        props {
            ID "id": Ty::Int, flag::READONLY;
            NAME "name": Ty::String, flag::READONLY;
            DESCRIPTION "description": Ty::String, flag::READONLY;
            X "x": Ty::Int, flag::READONLY;
            Y "y": Ty::Int, flag::READONLY;
            WIDTH "width": Ty::Int, flag::READONLY;
            HEIGHT "height": Ty::Int, flag::READONLY;
            SCALE "scale": Ty::Real, flag::READONLY;
            LAST_IPC_OBJECT "lastIpcObject": Ty::Var, flag::READONLY;
            ACTIVE_WORKSPACE "activeWorkspace": Ty::Object("HyprlandWorkspace"), flag::READONLY;
            SPECIAL_WORKSPACE "specialWorkspace": Ty::Object("HyprlandWorkspace"), flag::READONLY;
            FOCUSED "focused": Ty::Bool, flag::READONLY;
        }
    }
}

class! {
    HYPRLAND_WORKSPACE "HyprlandWorkspace", mod hyprland_workspace {
        qt: "qs::hyprland::ipc::HyprlandWorkspace";
        kind: Kind::Abstract("provided by the service");
        state: |_| Rc::new(Workspace);
        props {
            ADDRESS "address": Ty::String, flag::READONLY;
            ID "id": Ty::Int, flag::READONLY;
            TYPE "type": Ty::Enum("Enum"), flag::READONLY;
            NAME "name": Ty::String, flag::READONLY;
            ACTIVE "active": Ty::Bool, flag::READONLY;
            FOCUSED "focused": Ty::Bool, flag::READONLY;
            URGENT "urgent": Ty::Bool, flag::READONLY;
            HAS_FULLSCREEN "hasFullscreen": Ty::Bool, flag::READONLY;
            LAST_IPC_OBJECT "lastIpcObject": Ty::Var, flag::READONLY;
            MONITOR "monitor": Ty::Object("HyprlandMonitor"), flag::READONLY;
            TOPLEVELS "toplevels": Ty::Object("ObjectModel"), flag::READONLY;
        }
        methods {
            "activate" => |o, a| command!(o, a, api::Hyprland, |s| {
                s.activate_workspace(&o.string(hyprland_workspace::NAME));
            });
        }
    }
}

class! {
    HYPRLAND_TOPLEVEL "HyprlandToplevel", mod hyprland_toplevel {
        qt: "qs::hyprland::ipc::HyprlandToplevel";
        kind: Kind::Abstract("provided by the service");
        state: |_| Rc::new(Toplevel::default());
        attached: HYPRLAND_TOPLEVEL;
        props {
            ADDRESS "address": Ty::String, flag::READONLY;
            HANDLE "handle": Ty::Object("HyprlandToplevel"), flag::READONLY;
            WAYLAND "wayland": Ty::Object("Toplevel"), flag::READONLY;
            TITLE "title": Ty::String, flag::READONLY;
            ACTIVATED "activated": Ty::Bool, flag::READONLY;
            URGENT "urgent": Ty::Bool, flag::READONLY;
            LAST_IPC_OBJECT "lastIpcObject": Ty::Var, flag::READONLY;
            WORKSPACE "workspace": Ty::Object("HyprlandWorkspace"), flag::READONLY;
            MONITOR "monitor": Ty::Object("HyprlandMonitor"), flag::READONLY;
        }
    }
}

class! {
    HYPRLAND_EVENT "HyprlandEvent", mod hyprland_event {
        qt: "qs::hyprland::ipc::HyprlandIpcEvent";
        kind: Kind::Abstract("provided by the service");
        props {
            NAME "name": Ty::String, flag::READONLY;
            DATA "data": Ty::String, flag::READONLY;
        }
        methods {
            "parse" => hyprland_event_parse;
        }
    }
}

class! {
    GLOBAL_SHORTCUT "GlobalShortcut", mod global_shortcut {
        qt: "qs::hyprland::global_shortcuts::GlobalShortcut";
        state: |_| Rc::new(Shortcut::default());
        props {
            PRESSED "pressed": Ty::Bool, flag::READONLY;
            APPID "appid": Ty::String => Def::Str("quickshell");
            NAME "name": Ty::String;
            DESCRIPTION "description": Ty::String;
            TRIGGER_DESCRIPTION "triggerDescription": Ty::String;
        }
        signals {
            PRESSED_SIGNAL "pressed";
            RELEASED "released";
        }
    }
}

class! {
    HYPRLAND_FOCUS_GRAB "HyprlandFocusGrab", mod hyprland_focus_grab {
        qt: "qs::hyprland::focus_grab::HyprlandFocusGrab";
        state: |_| Rc::new(Grab::default());
        props {
            ACTIVE "active": Ty::Bool;
            WINDOWS "windows": Ty::Array;
        }
        signals {
            CLEARED "cleared";
        }
    }
}

class! {
    HYPRLAND_WINDOW "HyprlandWindow", mod hyprland_window {
        qt: "qs::hyprland::surface::HyprlandWindow";
        kind: Kind::Abstract("provided by the service");
        state: |_| Rc::new(Surface);
        attached: HYPRLAND_WINDOW;
        props {
            OPACITY "opacity": Ty::Real => Def::Num(1.);
            VISIBLE_MASK "visibleMask": Ty::Object("PendingRegion");
        }
    }
}

class! {
    HYPRLAND_WORKSPACE_TYPE "HyprlandWorkspaceType", mod hyprland_workspace_type {
        kind: Kind::Singleton;
        methods {
            "toString" => |_, a| Ok(Value::str(match arg(a, 0).number() as i32 {
                0 => "Normal",
                1 => "Special",
                _ => "Invalid",
            }));
        }
        enums {
            "Enum" {
                Normal = 0,
                Special = 1,
            }
        }
    }
}
struct Root;
impl Native for Root {
    fn begin(&self, o: &Obj) {
        for slot in [manager::MONITORS, manager::WORKSPACES, manager::TOPLEVELS] {
            model(o, slot)
        }
        #[cfg(target_os = "linux")]
        {
            let (env, log) = environment(o);
            let service = api::Hyprland::start(&env, &log, o.engine().waker());
            if let Some(path) = service.request_socket_path() {
                o.set(manager::REQUEST_SOCKET_PATH, path.to_string_lossy().as_ref())
            }
            if let Some(path) = service.event_socket_path() {
                o.set(manager::EVENT_SOCKET_PATH, path.to_string_lossy().as_ref())
            }
            listen!(o, api::Hyprland, Rc::new(service), linux::event);
        }
    }
}
fn hyprland_event_parse(o: &Obj, a: &[Value]) -> ResultValue {
    let count = arg(a, 0).number() as u16 as usize;
    let data = o.string(hyprland_event::DATA);
    let mut list = data.splitn(count.max(1), ',').map(Value::str).collect::<Vec<_>>();
    if count == 0 && data.is_empty() {
        list.clear()
    }
    list.resize_with(count.max(list.len()), || Value::str(""));
    Ok(list.into())
}

struct Workspace;
impl Native for Workspace {
    fn begin(&self, o: &Obj) {
        model(o, hyprland_workspace::TOPLEVELS)
    }
}
struct Surface;
impl Native for Surface {
    fn changed(&self, o: &Obj, _: Slot, _: &Value) {
        if let Some(host) = o.engine().provided::<Host>()
            && let Some(window) = o.parent()
        {
            host.0.surface(&window, o.num(hyprland_window::OPACITY), o.obj(hyprland_window::VISIBLE_MASK));
        }
    }
    fn filter(&self, o: &Obj, slot: Slot, v: Value) -> Option<Value> {
        if slot == hyprland_window::OPACITY && !(0.0..=1.0).contains(&v.number()) {
            o.warn("Cannot set HyprlandWindow.opacity to a value larger than 1.0 or smaller than 0.0");
            return None;
        }
        Some(v)
    }
}

#[cfg(target_os = "linux")]
use dux_services::compositor::hyprland as api;

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use crate::variant::variant_map;
    use keyed::relation;
    pub(super) fn event(o: &Obj, event: api::HyprlandEvent) {
        use api::{HyprlandEvent::*, HyprlandStatusChange::*};
        use manager::*;
        match event {
            Connected => {}
            Monitor(e) => keyed::apply(o, MONITORS, &HYPRLAND_MONITOR, e, monitor, monitor_change),
            Workspace(e) => keyed::apply(o, WORKSPACES, &HYPRLAND_WORKSPACE, e, workspace, workspace_change),
            Toplevel(e) => keyed::apply(o, TOPLEVELS, &HYPRLAND_TOPLEVEL, e, toplevel, toplevel_change),
            Changed(UsingLua(lua)) => o.set(USING_LUA, lua),
            Changed(FocusedWorkspace(key)) => o.set(FOCUSED_WORKSPACE, relation(o, &HYPRLAND_WORKSPACE, key)),
            Changed(FocusedMonitor(key)) => o.set(FOCUSED_MONITOR, relation(o, &HYPRLAND_MONITOR, key)),
            Changed(ActiveToplevel(key)) => o.set(ACTIVE_TOPLEVEL, relation(o, &HYPRLAND_TOPLEVEL, key)),
            RawEvent(msg) => {
                let event = child(o, &HYPRLAND_EVENT);
                event.set(hyprland_event::NAME, msg.name);
                event.set(hyprland_event::DATA, msg.data);
                o.emit(RAW_EVENT, &[event.clone().into()]);
                event.destroy_later();
            }
        }
    }

    fn members(o: &Obj, keys: Vec<dux_services::model::Key>) {
        let slot = hyprland_workspace::TOPLEVELS;
        let wanted =
            keys.into_iter().filter_map(|k| relation(o, &HYPRLAND_TOPLEVEL, Some(k)).as_object()).collect::<Vec<_>>();
        let mut shown = rows(o, slot);
        shown.retain(|row| {
            let keep = wanted.contains(row);
            if !keep {
                remove(o, slot, row)
            }
            keep
        });
        for (i, row) in wanted.iter().enumerate() {
            if shown.get(i) != Some(row) {
                if let Some(old) = shown.iter().position(|other| other == row) {
                    shown.remove(old);
                    remove(o, slot, row);
                }
                shown.insert(i, row.clone());
                update(o, slot, row, Some(i));
            }
        }
    }

    projection! { monitor, monitor_change, HyprlandMonitor, HyprlandMonitorChange, |o, v| {
        id / Id => o.set(hyprland_monitor::ID, v);
        name / Name => o.set(hyprland_monitor::NAME, v);
        description / Description => o.set(hyprland_monitor::DESCRIPTION, v);
        x / X => o.set(hyprland_monitor::X, v);
        y / Y => o.set(hyprland_monitor::Y, v);
        width / Width => o.set(hyprland_monitor::WIDTH, v);
        height / Height => o.set(hyprland_monitor::HEIGHT, v);
        scale / Scale => o.set(hyprland_monitor::SCALE, v);
        active_workspace / ActiveWorkspace => {
            o.set(hyprland_monitor::ACTIVE_WORKSPACE, relation(o, &HYPRLAND_WORKSPACE, v))
        };
        special_workspace / SpecialWorkspace => {
            o.set(hyprland_monitor::SPECIAL_WORKSPACE, relation(o, &HYPRLAND_WORKSPACE, v))
        };
        focused / Focused => o.set(hyprland_monitor::FOCUSED, v);
        last_ipc_object / LastIpcObject => o.set(hyprland_monitor::LAST_IPC_OBJECT, variant_map(o, &v));
    }}
    projection! { workspace, workspace_change, HyprlandWorkspace, HyprlandWorkspaceChange, |o, v| {
        address / Address => o.set(hyprland_workspace::ADDRESS, v);
        id / Id => o.set(hyprland_workspace::ID, v);
        kind / Type => o.set(hyprland_workspace::TYPE, v as i32);
        name / Name => o.set(hyprland_workspace::NAME, v);
        active / Active => o.set(hyprland_workspace::ACTIVE, v);
        focused / Focused => o.set(hyprland_workspace::FOCUSED, v);
        urgent / Urgent => o.set(hyprland_workspace::URGENT, v);
        has_fullscreen / HasFullscreen => o.set(hyprland_workspace::HAS_FULLSCREEN, v);
        monitor / Monitor => o.set(hyprland_workspace::MONITOR, relation(o, &HYPRLAND_MONITOR, v));
        toplevels / Toplevels => members(o, v);
        last_ipc_object / LastIpcObject => o.set(hyprland_workspace::LAST_IPC_OBJECT, variant_map(o, &v));
    }}
    projection! { toplevel, toplevel_change, HyprlandToplevel, HyprlandToplevelChange, |o, v| {
        address / Address => {
            o.set(hyprland_toplevel::ADDRESS, format!("{v:x}"))
        };
        title / Title => o.set(hyprland_toplevel::TITLE, v);
        activated / Activated => o.set(hyprland_toplevel::ACTIVATED, v);
        urgent / Urgent => o.set(hyprland_toplevel::URGENT, v);
        workspace / Workspace => o.set(hyprland_toplevel::WORKSPACE, relation(o, &HYPRLAND_WORKSPACE, v));
        monitor / Monitor => o.set(hyprland_toplevel::MONITOR, relation(o, &HYPRLAND_MONITOR, v));
        last_ipc_object / LastIpcObject => o.set(hyprland_toplevel::LAST_IPC_OBJECT, variant_map(o, &v));
    }}
}

/// Optional Hyprland Wayland extensions. The IPC socket alone cannot implement these.
/// The host retains weak references for callbacks on the engine thread.
pub struct Host(pub Rc<dyn Extensions>);
pub trait Extensions {
    fn shortcut(&self, shortcut: &Obj) -> bool;
    fn unregister(&self, shortcut: &Obj);
    fn surface(&self, window: &Obj, opacity: f64, mask: Option<Obj>);
}

#[derive(Default)]
struct Shortcut(Cell<bool>);
impl Native for Shortcut {
    fn complete(&self, o: &Obj) {
        crate::reload::after(o, |o| {
            if o.string(global_shortcut::NAME).is_empty() {
                o.warn("Unable to create GlobalShortcut with empty name.");
            } else if let Some(host) = o.engine().provided::<Host>() {
                o.state::<Shortcut>().unwrap().0.set(host.0.shortcut(o));
            }
        });
    }
    fn filter(&self, o: &Obj, slot: Slot, v: Value) -> Option<Value> {
        if self.0.get() && (global_shortcut::APPID..=global_shortcut::TRIGGER_DESCRIPTION).contains(&slot) {
            o.warn("GlobalShortcut cannot be modified after creation.");
            None
        } else {
            Some(v)
        }
    }
    fn leaving(&self, o: &Obj) {
        if self.0.get()
            && let Some(host) = o.engine().provided::<Host>()
        {
            host.0.unregister(o)
        }
    }
}
/// Publish the protocol event before pressedChanged, as the QML handler expects.
pub fn shortcut_event(o: &Obj, pressed: bool) {
    use global_shortcut::*;
    if !o.is_class(&GLOBAL_SHORTCUT) {
        return;
    }
    o.set_quiet(PRESSED, pressed);
    o.emit(if pressed { PRESSED_SIGNAL } else { RELEASED }, &[]);
    o.announce(PRESSED);
}

#[derive(Default)]
struct Grab {
    wanted: Cell<bool>,
    held: RefCell<Option<Rc<dyn FocusGrab>>>,
    /// Its windows, and what tells that one opens or closes.
    followed: RefCell<Vec<(WeakObj, u64)>>,
}
impl Grab {
    fn begin(&self, o: &Obj) {
        if !self.wanted.get() || !o.is_complete() || self.held.borrow().is_some() {
            return;
        }
        let weak = o.downgrade();
        let heard = Rc::new(move |on| {
            if let Some(o) = weak.upgrade().filter(|o| !o.is_ending()) {
                grab_event(&o, on)
            }
        });
        let Some(held) = compositor(o).and_then(|desktop| desktop.grab_focus(heard)) else {
            return o.warn(
                "The active compositor does not support the hyprland_focus_grab_v1 protocol. HyprlandFocusGrab will \
                 not work.",
            );
        };
        self.held.replace(Some(held));
        self.place(o)
    }
    fn place(&self, o: &Obj) {
        let Some(held) = self.held.borrow().clone() else { return };
        let windows = rows_of_windows(o, &o.get(hyprland_focus_grab::WINDOWS));
        let open = windows.iter().filter(|w| w.flag(window::window::BACKING));
        held.over(&open.filter_map(window::handle).collect::<Vec<_>>())
    }
    fn follow(&self, o: &Obj) {
        self.unfollow();
        let follow = |w: &Obj| {
            let weak = o.downgrade();
            let id = w.on(SigId::changed(window::window::BACKING), move |_, _| {
                if let Some(o) = weak.upgrade().filter(|o| !o.is_ending()) {
                    o.state::<Grab>().unwrap().place(&o)
                }
            });
            (w.downgrade(), id)
        };
        let all = rows_of_windows(o, &o.get(hyprland_focus_grab::WINDOWS)).iter().map(follow).collect();
        self.followed.replace(all);
    }
    fn unfollow(&self) {
        for (window, id) in self.followed.take() {
            window.disconnect(id);
        }
    }
    fn release(&self) {
        self.wanted.set(false);
        self.held.take();
    }
}
fn rows_of_windows(o: &Obj, v: &Value) -> Vec<Obj> {
    values(o, v).iter().filter_map(Value::as_object).filter(|w| w.is_class(&crate::window::WINDOW)).collect()
}
impl Native for Grab {
    fn complete(&self, o: &Obj) {
        self.begin(o)
    }
    fn filter(&self, o: &Obj, slot: Slot, v: Value) -> Option<Value> {
        if slot == hyprland_focus_grab::ACTIVE {
            if v.truthy() {
                self.wanted.set(true);
                self.begin(o)
            } else {
                self.release();
                publish(o, slot, false);
            }
            return None;
        }
        if slot != hyprland_focus_grab::WINDOWS {
            return Some(v);
        }
        Some(rows_of_windows(o, &v).into_iter().map(Value::from).collect::<Vec<_>>().into())
    }
    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if slot == hyprland_focus_grab::WINDOWS {
            self.follow(o);
            self.place(o)
        }
    }
    fn leaving(&self, _: &Obj) {
        self.unfollow();
        self.release()
    }
}
fn grab_event(o: &Obj, active: bool) {
    let grab = o.state::<Grab>().unwrap();
    if !grab.wanted.get() {
        return;
    }
    if !active {
        o.emit(hyprland_focus_grab::CLEARED, &[]);
        grab.release();
    }
    publish(o, hyprland_focus_grab::ACTIVE, active);
}

#[derive(Default)]
struct Toplevel(RefCell<Option<Rc<dux_engine::binding::Binding>>>);
impl Native for Toplevel {}

/// Pair a Wayland toplevel with the IPC object when its mapping protocol replies.
/// The IPC event can come on either side of the mapping.
pub fn map_toplevel(wayland: &Obj, address: u64) {
    use hyprland_toplevel::*;
    let e = wayland.engine();
    let Ok(root) = e.singleton(&e.native_type(&HYPRLAND)) else { return };
    let attached = wayland.attached(&HYPRLAND_TOPLEVEL);
    let hex = format!("{address:x}");
    attached.set(ADDRESS, hex.clone());
    attached.set(WAYLAND, wayland.clone());
    let weak = attached.downgrade();
    let model = root.obj(manager::TOPLEVELS).unwrap().downgrade();
    let binding = dux_engine::binding::Binding::effect(&attached, move || {
        let (Some(a), Some(m)) = (weak.upgrade(), model.upgrade()) else { return };
        let target = values(&m, &m.read(crate::models::object::VALUES))
            .iter()
            .filter_map(Value::as_object)
            .find(|t| t.read(ADDRESS).text().as_ref() == hex);
        if let Some(old) = a.obj(HANDLE)
            && !old.is_destroyed()
            && target.as_ref() != Some(&old)
        {
            old.set(WAYLAND, Value::Null)
        }
        if let Some(t) = &target {
            t.set(WAYLAND, a.parent())
        }
        a.set(HANDLE, target);
    });
    attached.state::<Toplevel>().unwrap().0.replace(Some(binding));
}

#[test]
fn mapping_and_event_arguments() {
    let o = crate::tests::qml(
        r#"import Quickshell.Hyprland
        Scope {
            GlobalShortcut { id: shortcut; name: "test"; onPressed: root.seen = pressed }
            id: root
            property bool seen: false
            property var key: shortcut
        }"#,
    );
    let shortcut = o.get_named("key").unwrap().as_object().unwrap();
    shortcut_event(&shortcut, true);
    assert!(o.get_named("seen").unwrap().truthy());
    let msg = child(&o, &HYPRLAND_EVENT);
    msg.set(hyprland_event::DATA, "monitor,title,rest");
    let parsed = hyprland_event_parse(&msg, &[2.into()]).unwrap();
    assert_eq!(values(&o, &parsed)[1].text().as_ref(), "title,rest");
    map_toplevel(&o, 0xdead);
    let root = o.engine().singleton(&o.engine().native_type(&HYPRLAND)).unwrap();
    let t = child(&root, &HYPRLAND_TOPLEVEL);
    t.set(hyprland_toplevel::ADDRESS, "dead");
    root.obj(manager::TOPLEVELS).unwrap().set(crate::models::object::VALUES, vec![t.clone().into()]);
    assert_eq!(o.attached(&HYPRLAND_TOPLEVEL).obj(hyprland_toplevel::HANDLE), Some(t.clone()));
    assert_eq!(t.obj(hyprland_toplevel::WAYLAND), Some(o.clone()));
    o.destroy();
    o.engine().shut_down();
}

#[test]
fn grab_preserves_derived_properties() {
    let o = crate::tests::qml(
        r#"import Quickshell.Hyprland
        HyprlandFocusGrab {
            property Timer releaseTimer: Timer {}
            property bool wanted: false
            Component.onCompleted: releaseTimer.stop()
        }"#,
    );
    assert!(!o.get_named("wanted").unwrap().truthy());
    o.destroy();
    o.engine().shut_down();
}
