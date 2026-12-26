// Ported from src/windowmanager of dux-qt-runtime (LGPL-3.0-only).
use super::*;
use dux_scene::{WorkspaceRequest, Workspaces};

pub(super) fn register(e: &Engine) {
    e.register(
        "Quickshell.WindowManager",
        &[],
        &[
            ("ScreenProjection", &SCREEN_PROJECTION),
            ("WindowManager", &WINDOW_MANAGER),
            ("Windowset", &WINDOWSET),
            ("WindowsetProjection", &WINDOWSET_PROJECTION),
        ],
    );
}

class! {
    SCREEN_PROJECTION "ScreenProjection": WINDOWSET_PROJECTION, mod screen_projection {
        qt: "qs::wm::ScreenProjection";
        kind: Kind::Abstract("provided by the service");
    }
}

class! {
    WINDOW_MANAGER "WindowManager", mod window_manager {
        qt: "qs::wm::WindowManagerQml";
        kind: Kind::Singleton;
        state: |_| Rc::new(Manager::default());
        props {
            WINDOWSETS "windowsets": Ty::Array, flag::READONLY;
            WINDOWSET_PROJECTIONS "windowsetProjections": Ty::Array, flag::READONLY;
        }
        methods {
            "screenProjection" => window_manager_screen_projection;
        }
    }
}

#[derive(Default)]
struct Manager {
    hold: RefCell<Option<dux_scene::Hold>>,
    last: RefCell<Workspaces>,
}
impl Native for Manager {
    fn begin(&self, o: &Obj) {
        let Some(desktop) = crate::compositor(o) else { return };
        let weak = o.downgrade();
        let heard = Rc::new(move |all: &Workspaces| {
            if let Some(o) = weak.upgrade().filter(|o| !o.is_ending()) {
                o.state::<Manager>().unwrap().last.replace(all.clone());
                told(&o)
            }
        });
        let Some(hold) = desktop.watch_workspaces(heard) else { return };
        self.hold.replace(Some(hold));
        crate::on_screens(o, told);
    }
}

class! {
    WINDOWSET "Windowset", mod windowset {
        qt: "qs::wm::Windowset";
        kind: Kind::Abstract("provided by the service");
        state: |_| Rc::new(Handle::default());
        props {
            ID "id": Ty::String, flag::READONLY;
            NAME "name": Ty::String, flag::READONLY;
            COORDINATES "coordinates": Ty::Array, flag::READONLY;
            ACTIVE "active": Ty::Bool, flag::READONLY;
            PROJECTION "projection": Ty::Object("WindowsetProjection"), flag::READONLY;
            SHOULD_DISPLAY "shouldDisplay": Ty::Bool, flag::READONLY;
            URGENT "urgent": Ty::Bool, flag::READONLY;
            CAN_ACTIVATE "canActivate": Ty::Bool, flag::READONLY;
            CAN_DEACTIVATE "canDeactivate": Ty::Bool, flag::READONLY;
            CAN_REMOVE "canRemove": Ty::Bool, flag::READONLY;
            CAN_SET_PROJECTION "canSetProjection": Ty::Bool, flag::READONLY;
        }
        methods {
            "activate" => |o, _| request(o, windowset::CAN_ACTIVATE, WorkspaceRequest::Activate);
            "deactivate" => |o, _| request(o, windowset::CAN_DEACTIVATE, WorkspaceRequest::Deactivate);
            "remove" => |o, _| request(o, windowset::CAN_REMOVE, WorkspaceRequest::Remove);
            "setProjection" => set_projection;
        }
    }
}

class! {
    WINDOWSET_PROJECTION "WindowsetProjection", mod windowset_projection {
        qt: "qs::wm::WindowsetProjection";
        kind: Kind::Abstract("provided by the service");
        state: |_| Rc::new(Handle::default());
        props {
            SCREENS "screens": Ty::Array, flag::READONLY;
            WINDOWSETS "windowsets": Ty::Array, flag::READONLY;
        }
    }
}
fn window_manager_screen_projection(o: &Obj, a: &[Value]) -> ResultValue {
    let Some(screen) = arg(a, 0).as_object() else { return Ok(Value::Null) };
    for p in screen.owned_children() {
        if p.is_class(&SCREEN_PROJECTION) {
            return Ok(p.into());
        }
    }
    let p = child(&screen, &SCREEN_PROJECTION);
    p.set(windowset_projection::SCREENS, vec![screen.into()]);
    let weak = p.downgrade();
    let manager = o.downgrade();
    let binding = dux_engine::binding::Binding::effect(&p, move || {
        let (Some(manager), Some(p)) = (manager.upgrade(), weak.upgrade()) else { return };
        let Some(screen) = p.parent() else { return };
        let sets = values(&manager, &manager.read(window_manager::WINDOWSETS))
            .into_iter()
            .filter(|v| {
                v.as_object()
                    .and_then(|ws| ws.read(windowset::PROJECTION).as_object())
                    .is_some_and(|group| contains(&group, &screen))
            })
            .collect::<Vec<_>>();
        assign_list(&p, windowset_projection::WINDOWSETS, sets);
    });
    p.state::<Handle>().unwrap().binding.replace(Some(binding));
    Ok(p.into())
}

fn contains(group: &Obj, screen: &Obj) -> bool {
    values(group, &group.read(windowset_projection::SCREENS)).iter().any(|v| v.as_object().as_ref() == Some(screen))
}

#[derive(Default)]
struct Handle {
    key: Cell<u64>,
    binding: RefCell<Option<Rc<dux_engine::binding::Binding>>>,
}
impl Native for Handle {}

fn key(o: &Obj) -> u64 {
    o.state::<Handle>().unwrap().key.get()
}

fn request(o: &Obj, permission: Slot, action: WorkspaceRequest) -> ResultValue {
    if o.flag(permission)
        && let Some(desktop) = crate::compositor(o)
    {
        desktop.ask_workspace(key(o), action)
    } else {
        o.warn("The compositor does not support this operation for this windowset")
    }
    Ok(Value::Undefined)
}
fn set_projection(o: &Obj, a: &[Value]) -> ResultValue {
    let Some(target) = arg(a, 0).as_object() else { return Ok(Value::Undefined) };
    let Some(root) = o.parent() else { return Ok(Value::Undefined) };
    let groups = objects(&root, window_manager::WINDOWSET_PROJECTIONS);
    let group = if target.is_class(&SCREEN_PROJECTION) {
        target.parent().and_then(|screen| groups.iter().find(|p| contains(p, &screen)))
    } else {
        groups.iter().find(|p| **p == target)
    };
    if let Some(group) = group {
        request(o, windowset::CAN_SET_PROJECTION, WorkspaceRequest::Assign(key(group)))
    } else {
        o.warn("Cannot assign a windowset to an unknown projection");
        Ok(Value::Undefined)
    }
}

fn objects(o: &Obj, slot: Slot) -> Vec<Obj> {
    values(o, &o.get(slot)).iter().filter_map(Value::as_object).collect()
}
fn reuse(root: &Obj, old: &mut Vec<Obj>, class: &'static Class, id: u64) -> Obj {
    if let Some(i) = old.iter().position(|o| key(o) == id) {
        return old.swap_remove(i);
    }
    let o = child(root, class);
    o.state::<Handle>().unwrap().key.set(id);
    o
}

fn told(root: &Obj) {
    use windowset::*;
    let snapshot = root.state::<Manager>().unwrap().last.borrow().clone();
    let mut all = Together::default();
    let mut previous = objects(root, window_manager::WINDOWSET_PROJECTIONS);
    let groups = snapshot
        .groups
        .into_iter()
        .map(|p| {
            let group = reuse(root, &mut previous, &WINDOWSET_PROJECTION, p.id);
            let screens = crate::screens_with(root.engine(), &p.screens);
            all.list(&group, windowset_projection::SCREENS, screens.into_iter().map(Value::from).collect());
            group
        })
        .collect::<Vec<_>>();
    let mut old = objects(root, window_manager::WINDOWSETS);
    let windows = snapshot
        .workspaces
        .into_iter()
        .map(|ws| {
            let o = reuse(root, &mut old, &WINDOWSET, ws.id);
            let projection = groups.iter().find(|p| Some(key(p)) == ws.group).cloned();
            all.set(&o, ID, ws.name_id);
            all.set(&o, NAME, ws.name);
            all.set(&o, ACTIVE, ws.active);
            all.set(&o, PROJECTION, projection);
            all.set(&o, SHOULD_DISPLAY, !ws.hidden);
            all.set(&o, URGENT, ws.urgent);
            all.set(&o, CAN_ACTIVATE, ws.can_activate);
            all.set(&o, CAN_DEACTIVATE, ws.can_deactivate);
            all.set(&o, CAN_REMOVE, ws.can_remove);
            all.set(&o, CAN_SET_PROJECTION, ws.can_assign);
            all.list(&o, COORDINATES, ws.coordinates.into_iter().map(Value::from).collect());
            o
        })
        .collect::<Vec<_>>();
    for group in &groups {
        let members =
            windows.iter().filter(|o| o.obj(PROJECTION).as_ref() == Some(group)).cloned().map(Value::from).collect();
        all.list(group, windowset_projection::WINDOWSETS, members);
    }
    all.list(root, window_manager::WINDOWSET_PROJECTIONS, groups.into_iter().map(Value::from).collect());
    all.list(root, window_manager::WINDOWSETS, windows.into_iter().map(Value::from).collect());
    all.tell();
    for stale in old.into_iter().chain(previous) {
        stale.destroy_later()
    }
}
