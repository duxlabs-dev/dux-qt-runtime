//! What Hyprland has beyond the shared protocols: input that goes to chosen windows only, and its own numbers for
//! everyone's windows. `capture.rs` has its pictures of windows.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::{Rc, Weak};

use dux_scene::{FocusGrab, Window};
use rune_wayland::protocol::wl_surface::WlSurface;
use rune_wayland::{Connection, Dispatch, QueueHandle, delegate_noop};

use super::desktop::{Lazy, fresh};
use super::link::State;
use super::protocols::{
    hyprland_focus_grab_manager_v1::HyprlandFocusGrabManagerV1,
    hyprland_focus_grab_v1::{self, HyprlandFocusGrabV1},
    hyprland_toplevel_mapping_manager_v1::HyprlandToplevelMappingManagerV1,
    hyprland_toplevel_window_mapping_handle_v1::{self, HyprlandToplevelWindowMappingHandleV1},
    zwlr_foreign_toplevel_handle_v1::ZwlrForeignToplevelHandleV1,
};
use super::{Later, RunePlatform};

#[derive(Default)]
pub(crate) struct Hyprland {
    manager: Lazy<HyprlandFocusGrabManagerV1>,
    mapping: Lazy<HyprlandToplevelMappingManagerV1>,
    grabs: RefCell<BTreeMap<u64, Rc<Grab>>>,
}

struct Grab {
    id: u64,
    wl: RefCell<HyprlandFocusGrabV1>,
    windows: RefCell<Vec<u64>>,
    /// The surfaces the compositor knows of.
    over: RefCell<Vec<(u64, WlSurface)>>,
    active: Cell<bool>,
    heard: Rc<dyn Fn(bool)>,
}

impl Grab {
    /// Windows get their surfaces and lose them while it lasts.
    fn settle(self: &Rc<Self>, p: &RunePlatform) {
        let surface = |id: u64| p.window(id).and_then(|w| w.surface());
        let wanted: Vec<_> = self.windows.borrow().iter().filter_map(|id| Some((*id, surface(*id)?))).collect();
        let before = self.over.replace(wanted.clone());
        if before == wanted {
            return;
        }
        let Some(link) = p.link() else { return };
        // A cleared event for the empty list can still be in flight.
        if before.is_empty() && self.active.get() {
            let Some(manager) = p.desk.hyprland.manager.known() else { return };
            self.wl.replace(manager.create_grab(&link.qh, self.id)).destroy();
        }
        let wl = self.wl.borrow();
        // The compositor forgets those that are gone by itself.
        for (id, s) in before.iter().filter(|b| !wanted.contains(b)) {
            if surface(*id).as_ref() == Some(s) {
                wl.remove_surface(s);
            }
        }
        let new: Vec<_> = wanted.iter().filter(|w| !before.contains(w)).collect();
        new.iter().for_each(|(_, s)| wl.add_surface(s));
        wl.commit();
        if new.is_empty() {
            return;
        }
        _ = link.conn.flush();
        if !self.active.replace(true) {
            // QML can release this grab and request another before returning to the loop.
            let grab = Rc::downgrade(self);
            p.later(Later::Call(Box::new(move || {
                if let Some(g) = grab.upgrade().filter(|g| g.active.get()) {
                    (g.heard)(true);
                }
            })));
        }
    }
}

impl Drop for Grab {
    fn drop(&mut self) {
        self.wl.get_mut().destroy();
    }
}

struct Handle {
    id: u64,
    platform: Weak<RunePlatform>,
}

impl FocusGrab for Handle {
    fn over(&self, windows: &[Rc<dyn Window>]) {
        let Some(p) = self.platform.upgrade() else { return };
        if let Some(g) = p.desk.hyprland.grab(self.id) {
            *g.windows.borrow_mut() = windows.iter().map(|w| w.id()).collect();
            g.settle(&p);
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        if let Some(p) = self.platform.upgrade() {
            p.desk.hyprland.grabs.borrow_mut().remove(&self.id);
        }
    }
}

impl Hyprland {
    fn grab(&self, id: u64) -> Option<Rc<Grab>> {
        self.grabs.borrow().get(&id).cloned()
    }

    pub fn settle(&self, p: &RunePlatform) {
        let all: Vec<_> = self.grabs.borrow().values().cloned().collect();
        all.iter().for_each(|g| g.settle(p));
    }
}

impl RunePlatform {
    pub(super) fn hold_focus(&self, heard: Rc<dyn Fn(bool)>) -> Option<Rc<dyn FocusGrab>> {
        let (link, hyprland) = (self.link()?, &self.desk.hyprland);
        let id = fresh();
        let wl = hyprland.manager.get(&link, 1)?.create_grab(&link.qh, id);
        let grab = Grab {
            id,
            wl: RefCell::new(wl),
            windows: RefCell::default(),
            over: RefCell::default(),
            active: Cell::new(false),
            heard,
        };
        hyprland.grabs.borrow_mut().insert(id, Rc::new(grab));
        Some(Rc::new(Handle { id, platform: self.me.clone() }))
    }

    /// Has Hyprland tell its number for a window, which its own socket names it by.
    pub(super) fn ask_address(&self, toplevel: &ZwlrForeignToplevelHandleV1, id: u64) {
        if let Some(link) = self.link()
            && let Some(mapping) = self.desk.hyprland.mapping.get(&link, 1)
        {
            mapping.get_window_for_toplevel_wlr(toplevel, &link.qh, id);
        }
    }
}

impl Dispatch<HyprlandFocusGrabV1, u64> for State {
    fn event(
        state: &mut Self,
        wl: &HyprlandFocusGrabV1,
        event: hyprland_focus_grab_v1::Event,
        id: &u64,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let hyprland_focus_grab_v1::Event::Cleared = event;
        if let Some(g) = state.platform.desk.hyprland.grab(*id)
            && *g.wl.borrow() == *wl
        {
            g.active.set(false);
            (g.heard)(false);
        }
    }
}

impl Dispatch<HyprlandToplevelWindowMappingHandleV1, u64> for State {
    fn event(
        state: &mut Self,
        handle: &HyprlandToplevelWindowMappingHandleV1,
        event: hyprland_toplevel_window_mapping_handle_v1::Event,
        id: &u64,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use hyprland_toplevel_window_mapping_handle_v1::Event as E;
        handle.destroy();
        if let E::WindowAddress { address_hi, address } = event {
            state.platform.desk.toplevels.set_address(*id, u64::from(address_hi) << 32 | u64::from(address));
        }
    }
}

delegate_noop!(State: ignore HyprlandFocusGrabManagerV1);
delegate_noop!(State: ignore HyprlandToplevelMappingManagerV1);
