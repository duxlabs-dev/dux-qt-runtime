//! Workspaces, as `ext-workspace-v1` tells of them.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use dux_scene::{Hold, Workspace, WorkspaceGroup, WorkspaceRequest, Workspaces};
use rune_wayland::{Connection, Dispatch, Proxy, QueueHandle, WEnum, event_created_child};

use super::desktop::{Heard, Lazy, fresh};
use super::link::State;
use super::protocols::{
    ext_workspace_group_handle_v1::{self, ExtWorkspaceGroupHandleV1},
    ext_workspace_handle_v1::{self, ExtWorkspaceHandleV1, WorkspaceCapabilities},
    ext_workspace_manager_v1::{self, ExtWorkspaceManagerV1},
};
use super::{Later, RunePlatform};

/// Numbers a group or a workspace from its first event on.
pub(crate) struct Number(u64);

#[derive(Default)]
pub(crate) struct Spaces {
    manager: Lazy<ExtWorkspaceManagerV1>,
    groups: RefCell<Vec<ExtWorkspaceGroupHandleV1>>,
    handles: RefCell<Vec<ExtWorkspaceHandleV1>>,
    next: RefCell<Workspaces>,
    /// The first facts are complete.
    told: Cell<bool>,
    heard: Heard<dyn Fn(&Workspaces)>,
}

impl Spaces {
    fn group(&self, id: &Number, f: impl FnOnce(&mut WorkspaceGroup)) {
        if let Some(g) = self.next.borrow_mut().groups.iter_mut().find(|g| g.id == id.0) {
            f(g);
        }
    }

    fn workspace(&self, id: &Number, f: impl FnOnce(&mut Workspace)) {
        if let Some(w) = self.next.borrow_mut().workspaces.iter_mut().find(|w| w.id == id.0) {
            f(w);
        }
    }

    fn done(&self) {
        self.told.set(true);
        let now = self.next.borrow().clone();
        self.heard.all().iter().for_each(|h| h(&now));
    }

    pub fn ask(&self, id: u64, what: WorkspaceRequest) {
        let handles = self.handles.borrow();
        let Some(w) = handles.iter().find(|w| number(*w) == Some(id)) else { return };
        match what {
            WorkspaceRequest::Activate => w.activate(),
            WorkspaceRequest::Deactivate => w.deactivate(),
            WorkspaceRequest::Remove => w.remove(),
            WorkspaceRequest::Assign(to) => {
                if let Some(g) = self.groups.borrow().iter().find(|g| number(*g) == Some(to)) {
                    w.assign(g);
                }
            }
        }
        if let Some(m) = self.manager.known() {
            m.commit();
        }
    }
}

fn number(of: &impl Proxy) -> Option<u64> {
    of.data::<Number>().map(|n| n.0)
}

impl RunePlatform {
    pub(super) fn watch_spaces(&self, heard: Rc<dyn Fn(&Workspaces)>) -> Option<Hold> {
        let spaces = &self.desk.workspaces;
        spaces.manager.get(&*self.link()?, 1)?;
        if spaces.told.get() {
            let (now, heard) = (spaces.next.borrow().clone(), heard.clone());
            self.later(Later::Call(Box::new(move || heard(&now))));
        }
        let id = spaces.heard.add(heard);
        Some(self.hold(move |p| p.desk.workspaces.heard.remove(id)))
    }
}

impl Dispatch<ExtWorkspaceManagerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ExtWorkspaceManagerV1,
        event: ext_workspace_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_workspace_manager_v1::Event as E;
        let spaces = &state.platform.desk.workspaces;
        match event {
            E::WorkspaceGroup { workspace_group: g } => {
                let id = number(&g).unwrap_or(0);
                spaces.next.borrow_mut().groups.push(WorkspaceGroup { id, screens: Vec::new() });
                spaces.groups.borrow_mut().push(g);
            }
            E::Workspace { workspace: w } => {
                let id = number(&w).unwrap_or(0);
                spaces.next.borrow_mut().workspaces.push(Workspace { id, ..Workspace::default() });
                spaces.handles.borrow_mut().push(w);
            }
            E::Done => spaces.done(),
            _ => {}
        }
    }

    event_created_child!(State, ExtWorkspaceManagerV1, [
        ext_workspace_manager_v1::EVT_WORKSPACE_GROUP_OPCODE => (ExtWorkspaceGroupHandleV1, Number(fresh())),
        ext_workspace_manager_v1::EVT_WORKSPACE_OPCODE => (ExtWorkspaceHandleV1, Number(fresh())),
    ]);
}

impl Dispatch<ExtWorkspaceGroupHandleV1, Number> for State {
    fn event(
        state: &mut Self,
        wl: &ExtWorkspaceGroupHandleV1,
        event: ext_workspace_group_handle_v1::Event,
        id: &Number,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_workspace_group_handle_v1::Event as E;
        let spaces = &state.platform.desk.workspaces;
        let screen = |o: &rune_wayland::protocol::wl_output::WlOutput| o.data::<u32>().map(|id| u64::from(*id));
        match event {
            E::OutputEnter { output } => spaces.group(id, |g| g.screens.extend(screen(&output))),
            E::OutputLeave { output } => spaces.group(id, |g| g.screens.retain(|s| Some(*s) != screen(&output))),
            E::WorkspaceEnter { workspace } => {
                if let Some(w) = workspace.data::<Number>() {
                    spaces.workspace(w, |w| w.group = Some(id.0));
                }
            }
            E::WorkspaceLeave { workspace } => {
                if let Some(w) = workspace.data::<Number>() {
                    spaces.workspace(w, |w| w.group = w.group.filter(|g| *g != id.0));
                }
            }
            E::Removed => {
                spaces.groups.borrow_mut().retain(|g| g != wl);
                spaces.next.borrow_mut().groups.retain(|g| g.id != id.0);
                wl.destroy();
            }
            _ => {}
        }
    }
}

impl Dispatch<ExtWorkspaceHandleV1, Number> for State {
    fn event(
        state: &mut Self,
        wl: &ExtWorkspaceHandleV1,
        event: ext_workspace_handle_v1::Event,
        id: &Number,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_workspace_handle_v1::{Event as E, State as S};
        let spaces = &state.platform.desk.workspaces;
        match event {
            E::Id { id: own } => spaces.workspace(id, |w| w.name_id = own),
            E::Name { name } => spaces.workspace(id, |w| w.name = name),
            E::Coordinates { coordinates } => spaces.workspace(id, |w| {
                w.coordinates = coordinates.as_chunks::<4>().0.iter().map(|b| u32::from_ne_bytes(*b)).collect();
            }),
            E::State { state: WEnum::Value(s) } => spaces.workspace(id, |w| {
                (w.active, w.urgent) = (s.contains(S::Active), s.contains(S::Urgent));
                w.hidden = s.contains(S::Hidden);
            }),
            E::Capabilities { capabilities: WEnum::Value(c) } => spaces.workspace(id, |w| {
                use WorkspaceCapabilities as C;
                (w.can_activate, w.can_deactivate) = (c.contains(C::Activate), c.contains(C::Deactivate));
                (w.can_remove, w.can_assign) = (c.contains(C::Remove), c.contains(C::Assign));
            }),
            E::Removed => {
                spaces.handles.borrow_mut().retain(|w| w != wl);
                spaces.next.borrow_mut().workspaces.retain(|w| w.id != id.0);
                wl.destroy();
            }
            _ => {}
        }
    }
}
