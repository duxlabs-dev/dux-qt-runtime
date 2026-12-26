//! What the compositor has for a desktop's shell: idling, shortcuts, everyone's windows, workspaces and the lock.

use wayland_protocols::ext::{
    foreign_toplevel_list::v1::server::{
        ext_foreign_toplevel_handle_v1::ExtForeignToplevelHandleV1,
        ext_foreign_toplevel_list_v1::ExtForeignToplevelListV1,
    },
    idle_notify::v1::server::{
        ext_idle_notification_v1::{self, ExtIdleNotificationV1},
        ext_idle_notifier_v1::{self, ExtIdleNotifierV1},
    },
    session_lock::v1::server::{
        ext_session_lock_manager_v1::{self, ExtSessionLockManagerV1},
        ext_session_lock_surface_v1::{self, ExtSessionLockSurfaceV1},
        ext_session_lock_v1::{self, ExtSessionLockV1},
    },
    workspace::v1::server::{
        ext_workspace_group_handle_v1::ExtWorkspaceGroupHandleV1,
        ext_workspace_handle_v1::{self, ExtWorkspaceHandleV1},
        ext_workspace_manager_v1::{self, ExtWorkspaceManagerV1},
    },
};
use wayland_protocols::wp::{
    idle_inhibit::zv1::server::{
        zwp_idle_inhibit_manager_v1::{self, ZwpIdleInhibitManagerV1},
        zwp_idle_inhibitor_v1::{self, ZwpIdleInhibitorV1},
    },
    keyboard_shortcuts_inhibit::zv1::server::{
        zwp_keyboard_shortcuts_inhibit_manager_v1::{self, ZwpKeyboardShortcutsInhibitManagerV1},
        zwp_keyboard_shortcuts_inhibitor_v1::{self, ZwpKeyboardShortcutsInhibitorV1},
    },
};
use wayland_protocols_wlr::foreign_toplevel::v1::server::{
    zwlr_foreign_toplevel_handle_v1::{self, ZwlrForeignToplevelHandleV1},
    zwlr_foreign_toplevel_manager_v1::ZwlrForeignToplevelManagerV1,
};
use wayland_server::protocol::{wl_output::WlOutput, wl_surface::WlSurface};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource};

use super::server::{Server, global, nothing, requests};

pub struct Idler {
    pub wl: ExtIdleNotificationV1,
    pub ms: u32,
    pub respects: bool,
}

#[derive(Default)]
pub struct Desk {
    pub idlers: Vec<Idler>,
    pub awake: Vec<WlSurface>,
    pub shortcuts: Vec<(ZwpKeyboardShortcutsInhibitorV1, WlSurface)>,
    pub manager: Option<ZwlrForeignToplevelManagerV1>,
    pub list: Option<ExtForeignToplevelListV1>,
    pub spaces: Option<ExtWorkspaceManagerV1>,
    pub lock: Option<ExtSessionLockV1>,
    pub unlocked: bool,
    /// The output that the lock last got a surface for.
    pub covered: Option<WlOutput>,
    /// What was asked of someone's window or of a workspace.
    pub asked: Vec<String>,
}

pub fn globals(h: &DisplayHandle) {
    h.create_global::<Server, ExtIdleNotifierV1, _>(2, ());
    h.create_global::<Server, ZwpIdleInhibitManagerV1, _>(1, ());
    h.create_global::<Server, ZwpKeyboardShortcutsInhibitManagerV1, _>(1, ());
    h.create_global::<Server, ZwlrForeignToplevelManagerV1, _>(3, ());
    h.create_global::<Server, ExtForeignToplevelListV1, _>(1, ());
    h.create_global::<Server, ExtWorkspaceManagerV1, _>(1, ());
    h.create_global::<Server, ExtSessionLockManagerV1, _>(1, ());
}

impl Server {
    pub fn size_lock(&mut self, surface: &WlSurface, size: (i32, i32)) {
        let serial = self.next();
        let s = self.surface(surface);
        s.sizes.insert(serial, size);
        s.lock.as_ref().unwrap().configure(serial, size.0 as u32, size.1 as u32);
    }

    fn make<I: Resource + 'static, D: Send + Sync + 'static>(&self, by: &impl Resource, data: D) -> I
    where
        Self: Dispatch<I, D>,
    {
        let client = by.client().expect("a client");
        client.create_resource::<I, D, Self>(&self.handle, by.version(), data).expect("an object")
    }

    /// Someone's window, for the client that manages them.
    pub fn managed(&self, name: &'static str) -> ZwlrForeignToplevelHandleV1 {
        let m = self.desk.manager.as_ref().expect("a manager");
        let handle = self.make(m, name);
        m.toplevel(&handle);
        handle
    }

    pub fn listed(&self) -> ExtForeignToplevelHandleV1 {
        let l = self.desk.list.as_ref().expect("a list");
        let handle = self.make(l, ());
        l.toplevel(&handle);
        handle
    }

    pub fn group(&self) -> ExtWorkspaceGroupHandleV1 {
        let m = self.desk.spaces.as_ref().expect("a manager");
        let handle = self.make(m, ());
        m.workspace_group(&handle);
        handle
    }

    pub fn workspace(&self, name: &'static str) -> ExtWorkspaceHandleV1 {
        let m = self.desk.spaces.as_ref().expect("a manager");
        let handle = self.make(m, name);
        m.workspace(&handle);
        handle
    }
}

global!(ExtIdleNotifierV1, ZwpIdleInhibitManagerV1, ZwpKeyboardShortcutsInhibitManagerV1, ExtSessionLockManagerV1);
nothing! {
    ZwlrForeignToplevelManagerV1, ();
    ExtForeignToplevelListV1, ();
    ExtForeignToplevelHandleV1, ();
    ExtWorkspaceGroupHandleV1, ();
}

/// Globals that are kept to tell of things later.
macro_rules! kept {
    ($($kind:ty, $field:ident;)*) => {$(
        impl GlobalDispatch<$kind, ()> for Server {
            fn bind(
                s: &mut Self, _: &DisplayHandle, _: &Client, new: New<$kind>, _: &(), init: &mut DataInit<'_, Self>,
            ) {
                s.desk.$field = Some(init.init(new, ()));
            }
        }
    )*};
}

kept! {
    ZwlrForeignToplevelManagerV1, manager;
    ExtForeignToplevelListV1, list;
    ExtWorkspaceManagerV1, spaces;
}

requests! {
    ExtIdleNotifierV1, (), ext_idle_notifier_v1::Request, |s, _o, r, _d, init| {
        use ext_idle_notifier_v1::Request as R;
        let (id, ms, respects) = match r {
            R::GetIdleNotification { id, timeout, .. } => (id, timeout, true),
            R::GetInputIdleNotification { id, timeout, .. } => (id, timeout, false),
            _ => return,
        };
        let wl = init.init(id, ());
        s.desk.idlers.push(Idler { wl, ms, respects });
    };
    ExtIdleNotificationV1, (), ext_idle_notification_v1::Request, |s, o, _r, _d, _init| {
        s.desk.idlers.retain(|i| i.wl != *o);
    };
    ZwpIdleInhibitManagerV1, (), zwp_idle_inhibit_manager_v1::Request, |s, _o, r, _d, init| {
        if let zwp_idle_inhibit_manager_v1::Request::CreateInhibitor { id, surface } = r {
            init.init(id, surface.clone());
            s.desk.awake.push(surface);
        }
    };
    ZwpIdleInhibitorV1, WlSurface, zwp_idle_inhibitor_v1::Request, |s, _o, _r, d, _init| {
        s.desk.awake.retain(|a| a != d);
    };
    ZwpKeyboardShortcutsInhibitManagerV1, (), zwp_keyboard_shortcuts_inhibit_manager_v1::Request,
        |s, _o, r, _d, init| {
        if let zwp_keyboard_shortcuts_inhibit_manager_v1::Request::InhibitShortcuts { id, surface, .. } = r {
            if s.desk.shortcuts.iter().any(|i| i.1 == surface) {
                s.errors.insert("a second shortcuts inhibitor for a surface".into());
            }
            let wl = init.init(id, ());
            s.desk.shortcuts.push((wl, surface));
        }
    };
    ZwpKeyboardShortcutsInhibitorV1, (), zwp_keyboard_shortcuts_inhibitor_v1::Request, |s, o, _r, _d, _init| {
        s.desk.shortcuts.retain(|i| i.0 != *o);
    };
    ZwlrForeignToplevelHandleV1, &'static str, zwlr_foreign_toplevel_handle_v1::Request, |s, _o, r, d, _init| {
        use zwlr_foreign_toplevel_handle_v1::Request as R;
        let what = match r {
            R::Activate { .. } => "activate".into(),
            R::Close => "close".into(),
            R::SetMaximized => "maximize".into(),
            R::UnsetMinimized => "unminimize".into(),
            R::SetFullscreen { output } => format!("fullscreen {}", output.is_some()),
            R::SetRectangle { x, y, width, height, .. } => format!("at {x} {y} {width} {height}"),
            R::Destroy => "forget".into(),
            other => format!("{other:?}"),
        };
        s.desk.asked.push(format!("{d}: {what}"));
    };
    ExtWorkspaceManagerV1, (), ext_workspace_manager_v1::Request, |s, _o, r, _d, _init| {
        if let ext_workspace_manager_v1::Request::Commit = r {
            s.desk.asked.push("commit".into());
        }
    };
    ExtWorkspaceHandleV1, &'static str, ext_workspace_handle_v1::Request, |s, _o, r, d, _init| {
        use ext_workspace_handle_v1::Request as R;
        let what = match r {
            R::Activate => "activate",
            R::Assign { .. } => "assign",
            R::Destroy => "forget",
            _ => "something",
        };
        s.desk.asked.push(format!("{d}: {what}"));
    };
    ExtSessionLockManagerV1, (), ext_session_lock_manager_v1::Request, |s, _o, r, _d, init| {
        if let ext_session_lock_manager_v1::Request::Lock { id } = r {
            s.desk.lock = Some(init.init(id, ()));
            s.desk.unlocked = false;
            s.desk.covered = None;
        }
    };
    ExtSessionLockV1, (), ext_session_lock_v1::Request, |s, _o, r, _d, init| {
        use ext_session_lock_v1::Request as R;
        match r {
            R::GetLockSurface { id, surface, output } => {
                // As niri has it, whatever became of the first.
                if s.desk.covered.replace(output.clone()) == Some(output) {
                    s.errors.insert("a second lock surface for an output".into());
                }
                let lock = init.init(id, surface.clone());
                let on = s.surface(&surface);
                on.title = "lock".into();
                on.lock = Some(lock);
                s.size_lock(&surface, (2000, 1000));
            }
            R::UnlockAndDestroy => (s.desk.lock, s.desk.unlocked) = (None, true),
            R::Destroy => s.desk.lock = None,
            _ => {}
        }
    };
    ExtSessionLockSurfaceV1, WlSurface, ext_session_lock_surface_v1::Request, |s, _o, r, d, _init| {
        match r {
            ext_session_lock_surface_v1::Request::AckConfigure { serial } => s.surface(d).acked = serial,
            ext_session_lock_surface_v1::Request::Destroy => s.surface(d).lock = None,
            _ => {}
        }
    };
}
