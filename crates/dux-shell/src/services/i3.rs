// Ported from src/x11/i3/ipc of dux-qt-runtime (LGPL-3.0-only).
use super::*;

pub(super) fn register(e: &Engine) {
    e.register(
        "Quickshell.I3",
        &[],
        &[
            ("I3Event", &I3_EVENT),
            ("I3IpcListener", &I3_IPC_LISTENER),
            ("I3Monitor", &I3_MONITOR),
            ("I3", &I3),
            ("I3Workspace", &I3_WORKSPACE),
        ],
    );
}

class! {
    I3_EVENT "I3Event", mod i3_event {
        qt: "qs::i3::ipc::I3IpcEvent";
        kind: Kind::Abstract("I3IpcEvents cannot be created.");
        props {
            TYPE "type": Ty::String, flag::READONLY;
            DATA "data": Ty::String, flag::READONLY;
        }
    }
}

class! {
    I3_IPC_LISTENER "I3IpcListener", mod i3_ipc_listener {
        qt: "qs::i3::ipc::I3IpcListener";
        state: |_| Rc::new(Listener::default());
        props {
            SUBSCRIPTIONS "subscriptions": Ty::Array;
        }
        signals {
            IPC_EVENT "ipcEvent"("event");
        }
    }
}

class! {
    I3_MONITOR "I3Monitor", mod i3_monitor {
        qt: "qs::i3::ipc::I3Monitor";
        kind: Kind::Abstract("I3Monitors must be retrieved from the I3IpcController object.");
        props {
            ID "id": Ty::Int, flag::READONLY;
            NAME "name": Ty::String, flag::READONLY;
            POWER "power": Ty::Bool, flag::READONLY;
            ACTIVE_WORKSPACE "activeWorkspace": Ty::Object("I3Workspace"), flag::READONLY;
            FOCUSED_WORKSPACE "focusedWorkspace": Ty::Object("I3Workspace"), flag::READONLY;
            X "x": Ty::Int, flag::READONLY;
            Y "y": Ty::Int, flag::READONLY;
            WIDTH "width": Ty::Int, flag::READONLY;
            HEIGHT "height": Ty::Int, flag::READONLY;
            SCALE "scale": Ty::Real, flag::READONLY;
            FOCUSED "focused": Ty::Bool, flag::READONLY;
            LAST_IPC_OBJECT "lastIpcObject": Ty::Var, flag::READONLY;
        }
    }
}

class! {
    I3 "I3", mod manager {
        qt: "qs::i3::ipc::I3IpcQml";
        kind: Kind::Singleton;
        state: |_| Rc::new(Root);
        props {
            SOCKET_PATH "socketPath": Ty::String, flag::READONLY;
            FOCUSED_WORKSPACE "focusedWorkspace": Ty::Object("I3Workspace"), flag::READONLY;
            FOCUSED_MONITOR "focusedMonitor": Ty::Object("I3Monitor"), flag::READONLY;
            MONITORS "monitors": Ty::Object("ObjectModel"), flag::READONLY;
            WORKSPACES "workspaces": Ty::Object("ObjectModel"), flag::READONLY;
        }
        signals {
            RAW_EVENT "rawEvent"("event");
            CONNECTED "connected";
        }
        methods {
            "dispatch" => |o, a| command!(o, a, api::I3, |s| {
                s.dispatch(&arg(a, 0).text());
            });
            "refreshMonitors" => |o, a| command!(o, a, api::I3, |s| {
                s.refresh_monitors();
            });
            "refreshWorkspaces" => |o, a| command!(o, a, api::I3, |s| {
                s.refresh_workspaces();
            });
            "findWorkspaceByName" => i3_find_workspace_by_name;
            "findMonitorByName" => i3_find_monitor_by_name;
            "monitorFor" => |o, a| monitor_for(o, a, manager::MONITORS);
        }
    }
}

class! {
    I3_WORKSPACE "I3Workspace", mod i3_workspace {
        qt: "qs::i3::ipc::I3Workspace";
        kind: Kind::Abstract("I3Workspaces must be retrieved from the I3 object.");
        props {
            ID "id": Ty::Int, flag::READONLY;
            NAME "name": Ty::String, flag::READONLY;
            NUMBER "number": Ty::Int, flag::READONLY;
            NUM "num": Ty::Int, flag::READONLY;
            URGENT "urgent": Ty::Bool, flag::READONLY;
            ACTIVE "active": Ty::Bool, flag::READONLY;
            FOCUSED "focused": Ty::Bool, flag::READONLY;
            MONITOR "monitor": Ty::Object("I3Monitor"), flag::READONLY;
            LAST_IPC_OBJECT "lastIpcObject": Ty::Var, flag::READONLY;
        }
        methods {
            "activate" => |o, a| command!(o, a, api::I3, |s| {
                s.activate_workspace(o.num(i3_workspace::NUMBER) as i32);
            });
        }
    }
}
struct Root;
impl Native for Root {
    fn begin(&self, o: &Obj) {
        model(o, manager::MONITORS);
        model(o, manager::WORKSPACES);
        #[cfg(target_os = "linux")]
        {
            let (env, log) = environment(o);
            let service = api::I3::start(&env, &log, o.engine().waker());
            o.set(manager::SOCKET_PATH, service.socket_path().unwrap_or_default());
            listen!(o, api::I3, Rc::new(service), linux::event);
        }
    }
}
fn i3_find_workspace_by_name(o: &Obj, a: &[Value]) -> ResultValue {
    named(o, manager::WORKSPACES, &arg(a, 0).to_string())
}
fn i3_find_monitor_by_name(o: &Obj, a: &[Value]) -> ResultValue {
    named(o, manager::MONITORS, &arg(a, 0).to_string())
}

#[cfg(target_os = "linux")]
use dux_services::compositor::i3 as api;
#[derive(Default)]
struct Listener {
    #[cfg(target_os = "linux")]
    service: RefCell<Option<api::I3Listener>>,
}
impl Native for Listener {
    #[cfg(target_os = "linux")]
    fn complete(&self, o: &Obj) {
        crate::reload::after(o, linux::subscribe)
    }
    #[cfg(target_os = "linux")]
    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if slot == i3_ipc_listener::SUBSCRIPTIONS && o.is_complete() && crate::reload::ready(o) {
            linux::subscribe(o)
        }
    }
    #[cfg(target_os = "linux")]
    fn leaving(&self, _: &Obj) {
        self.service.take();
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use crate::variant::variant_map;
    use keyed::relation;
    #[derive(Default)]
    struct Listeners(RefCell<std::collections::HashMap<u64, WeakObj>>);
    pub(super) fn subscribe(o: &Obj) {
        let e = o.engine();
        let listener = o.state::<Listener>().unwrap();
        listener.service.take();
        let names = values(o, &o.get(i3_ipc_listener::SUBSCRIPTIONS)).iter().map(Value::to_string).collect::<Vec<_>>();
        if names.is_empty() {
            return;
        }
        let (env, log) = environment(o);
        listener.service.replace(Some(api::I3Listener::start(&env, &log, names, e.waker())));
        e.provided_or(Listeners::default).0.borrow_mut().insert(o.id(), o.downgrade());
        e.on_poll(poll);
    }
    fn poll(e: &Engine) {
        e.provided_or(Listeners::default).0.borrow_mut().retain(|_, weak| {
            let Some(o) = weak.upgrade() else { return false };
            let listener = o.state::<Listener>().unwrap().service.borrow();
            let Some(service) = listener.as_ref() else { return false };
            for msg in service.drain() {
                let weak = weak.clone();
                e.later(move || {
                    if let Some(o) = weak.upgrade() {
                        message(&o, i3_ipc_listener::IPC_EVENT, msg)
                    }
                });
            }
            true
        });
    }
    fn message(o: &Obj, signal: dux_engine::SigId, msg: api::I3Message) {
        let event = child(o, &I3_EVENT);
        event.set(i3_event::TYPE, msg.kind);
        event.set(i3_event::DATA, msg.data);
        o.emit(signal, &[event.clone().into()]);
        event.destroy_later();
    }
    pub(super) fn event(o: &Obj, event: api::I3Event) {
        use api::{I3Event::*, I3StatusChange::*};
        use manager::*;
        match event {
            Connected => o.emit(CONNECTED, &[]),
            Monitor(e) => keyed::apply(o, MONITORS, &I3_MONITOR, e, monitor, monitor_change),
            Workspace(e) => keyed::apply(o, WORKSPACES, &I3_WORKSPACE, e, workspace, workspace_change),
            Changed(FocusedWorkspace(key)) => o.set(FOCUSED_WORKSPACE, relation(o, &I3_WORKSPACE, key)),
            Changed(FocusedMonitor(key)) => o.set(FOCUSED_MONITOR, relation(o, &I3_MONITOR, key)),
            RawEvent(msg) => message(o, RAW_EVENT, msg),
        }
    }
    projection! { monitor, monitor_change, I3Monitor, I3MonitorChange, |o, v| {
        id / Id => o.set(i3_monitor::ID, v);
        name / Name => o.set(i3_monitor::NAME, v);
        power / Power => o.set(i3_monitor::POWER, v);
        active_workspace / ActiveWorkspace => {
            let workspace = relation(o, &I3_WORKSPACE, v);
            o.set_together(&[(i3_monitor::ACTIVE_WORKSPACE, workspace.clone()), (i3_monitor::FOCUSED_WORKSPACE, workspace)]);
        };
        x / X => o.set(i3_monitor::X, v);
        y / Y => o.set(i3_monitor::Y, v);
        width / Width => o.set(i3_monitor::WIDTH, v);
        height / Height => o.set(i3_monitor::HEIGHT, v);
        scale / Scale => o.set(i3_monitor::SCALE, v);
        focused / Focused => o.set(i3_monitor::FOCUSED, v);
        last_ipc_object / LastIpcObject => o.set(i3_monitor::LAST_IPC_OBJECT, variant_map(o, &v));
    }}
    projection! { workspace, workspace_change, I3Workspace, I3WorkspaceChange, |o, v| {
        id / Id => o.set(i3_workspace::ID, v);
        name / Name => o.set(i3_workspace::NAME, v);
        number / Number => o.set_together(&[(i3_workspace::NUMBER, v.into()), (i3_workspace::NUM, v.into())]);
        urgent / Urgent => o.set(i3_workspace::URGENT, v);
        active / Active => o.set(i3_workspace::ACTIVE, v);
        focused / Focused => o.set(i3_workspace::FOCUSED, v);
        monitor / Monitor => o.set(i3_workspace::MONITOR, relation(o, &I3_MONITOR, v));
        last_ipc_object / LastIpcObject => o.set(i3_workspace::LAST_IPC_OBJECT, variant_map(o, &v));
    }}
}
