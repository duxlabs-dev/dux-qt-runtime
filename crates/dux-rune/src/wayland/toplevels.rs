//! The windows of every program, from the two protocols that tell of them.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use dux_scene::{Hold, Toplevel, ToplevelEvent, ToplevelList, ToplevelRequest, Window};
use rune_wayland::protocol::wl_output::WlOutput;
use rune_wayland::{Connection, Dispatch, Proxy, QueueHandle, event_created_child};

use super::desktop::{Heard, Lazy, fresh};
use super::link::State;
use super::protocols::{
    ext_foreign_toplevel_handle_v1::{self, ExtForeignToplevelHandleV1},
    ext_foreign_toplevel_list_v1::{self, ExtForeignToplevelListV1},
    zwlr_foreign_toplevel_handle_v1::{self, ZwlrForeignToplevelHandleV1},
    zwlr_foreign_toplevel_manager_v1::{self, ZwlrForeignToplevelManagerV1},
};
use super::units;
use super::{Later, RunePlatform};

/// Numbers a toplevel from its first event on.
pub(crate) struct Number(u64);

enum Handle {
    Managed(ZwlrForeignToplevelHandleV1),
    Listed(ExtForeignToplevelHandleV1),
}

struct Known {
    wl: Handle,
    /// Its first facts are complete.
    told: bool,
    now: Toplevel,
}

impl Known {
    fn list(&self) -> ToplevelList {
        match self.wl {
            Handle::Managed(_) => ToplevelList::Managed,
            Handle::Listed(_) => ToplevelList::Listed,
        }
    }
}

#[derive(Default)]
pub(crate) struct Toplevels {
    manager: Lazy<ZwlrForeignToplevelManagerV1>,
    list: Lazy<ExtForeignToplevelListV1>,
    known: RefCell<BTreeMap<u64, Known>>,
    managed: Heard<dyn Fn(ToplevelEvent)>,
    listed: Heard<dyn Fn(ToplevelEvent)>,
}

impl Toplevels {
    fn heard(&self, list: ToplevelList) -> &Heard<dyn Fn(ToplevelEvent)> {
        match list {
            ToplevelList::Managed => &self.managed,
            ToplevelList::Listed => &self.listed,
        }
    }

    fn edit(&self, id: &Number, f: impl FnOnce(&mut Toplevel)) {
        if let Some(k) = self.known.borrow_mut().get_mut(&id.0) {
            f(&mut k.now);
        }
    }

    fn add(&self, wl: Handle, id: u64) {
        let now = Toplevel { id, ..Toplevel::default() };
        self.known.borrow_mut().insert(id, Known { wl, told: false, now });
    }

    fn is_told(&self, id: u64) -> bool {
        self.known.borrow().get(&id).is_some_and(|k| k.told)
    }

    pub fn set_address(&self, id: u64, address: u64) {
        self.edit(&Number(id), |t| t.address = Some(address));
        self.tell(id);
    }

    fn tell(&self, id: u64) {
        let known = self.known.borrow_mut().get_mut(&id).map(|k| {
            k.told = true;
            (k.list(), k.now.clone())
        });
        if let Some((list, now)) = known {
            self.heard(list).all().iter().for_each(|h| h(ToplevelEvent::Changed(now.clone())));
        }
    }

    fn close(&self, id: u64) {
        let Some(gone) = self.known.borrow_mut().remove(&id) else { return };
        match &gone.wl {
            Handle::Managed(h) => h.destroy(),
            Handle::Listed(h) => h.destroy(),
        }
        let mut orphans = Vec::new();
        for (id, k) in self.known.borrow_mut().iter_mut().filter(|(_, k)| k.now.parent == Some(gone.now.id)) {
            k.now.parent = None;
            if k.told {
                orphans.push(*id);
            }
        }
        orphans.into_iter().for_each(|o| self.tell(o));
        if gone.told {
            self.heard(gone.list()).all().iter().for_each(|h| h(ToplevelEvent::Closed(id)));
        }
    }

    pub fn managed(&self, id: u64) -> Option<ZwlrForeignToplevelHandleV1> {
        match &self.known.borrow().get(&id)?.wl {
            Handle::Managed(h) => Some(h.clone()),
            Handle::Listed(_) => None,
        }
    }

    pub fn listed(&self, id: u64) -> Option<ExtForeignToplevelHandleV1> {
        match &self.known.borrow().get(&id)?.wl {
            Handle::Listed(h) => Some(h.clone()),
            Handle::Managed(_) => None,
        }
    }

    pub fn screen_gone(&self, screen: u64) {
        let mut left = Vec::new();
        for (id, k) in self.known.borrow_mut().iter_mut().filter(|(_, k)| k.now.screens.contains(&screen)) {
            k.now.screens.retain(|s| *s != screen);
            if k.told {
                left.push(*id);
            }
        }
        left.into_iter().for_each(|id| self.tell(id));
    }
}

impl RunePlatform {
    pub(super) fn watch_list(&self, list: ToplevelList, heard: Rc<dyn Fn(ToplevelEvent)>) -> Option<Hold> {
        let (link, tops) = (self.link()?, &self.desk.toplevels);
        match list {
            ToplevelList::Managed => _ = tops.manager.get(&link, 3)?,
            ToplevelList::Listed => _ = tops.list.get(&link, 1)?,
        }
        let known = tops.known.borrow();
        for k in known.values().filter(|k| k.told && k.list() == list) {
            let (now, heard) = (k.now.clone(), heard.clone());
            self.later(Later::Call(Box::new(move || heard(ToplevelEvent::Changed(now)))));
        }
        let id = tops.heard(list).add(heard);
        Some(self.hold(move |p| p.desk.toplevels.heard(list).remove(id)))
    }

    pub(super) fn ask_handle(&self, id: u64, what: ToplevelRequest<'_>) {
        let known = self.desk.toplevels.known.borrow();
        let Some(Handle::Managed(h)) = known.get(&id).map(|k| &k.wl) else { return };
        use ToplevelRequest as R;
        match what {
            R::Activate => {
                if let Some(seat) = self.seat() {
                    h.activate(&seat.wl);
                }
            }
            R::Close => h.close(),
            R::Maximize(true) => h.set_maximized(),
            R::Maximize(false) => h.unset_maximized(),
            R::Minimize(true) => h.set_minimized(),
            R::Minimize(false) => h.unset_minimized(),
            R::Fullscreen(..) if h.version() < 2 => {}
            R::Fullscreen(true, on) => h.set_fullscreen(self.output(on).as_ref()),
            R::Fullscreen(false, _) => h.unset_fullscreen(),
            R::Rectangle(window, at) => {
                let at = units::times(at.unwrap_or_default(), units::zoom());
                if let Some(surface) = self.window(Window::id(window)).and_then(|w| w.surface()) {
                    h.set_rectangle(&surface, at.x as i32, at.y as i32, at.w as i32, at.h as i32);
                }
            }
        }
    }
}

fn screen(o: &WlOutput) -> Option<u64> {
    o.data::<u32>().map(|id| u64::from(*id))
}

impl Dispatch<ZwlrForeignToplevelManagerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwlrForeignToplevelManagerV1,
        event: zwlr_foreign_toplevel_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwlr_foreign_toplevel_manager_v1::Event::Toplevel { toplevel } = event
            && let Some(id) = toplevel.data::<Number>().map(|n| n.0)
        {
            state.platform.desk.toplevels.add(Handle::Managed(toplevel), id);
        }
    }

    event_created_child!(State, ZwlrForeignToplevelManagerV1, [
        zwlr_foreign_toplevel_manager_v1::EVT_TOPLEVEL_OPCODE => (ZwlrForeignToplevelHandleV1, Number(fresh())),
    ]);
}

impl Dispatch<ZwlrForeignToplevelHandleV1, Number> for State {
    fn event(
        state: &mut Self,
        handle: &ZwlrForeignToplevelHandleV1,
        event: zwlr_foreign_toplevel_handle_v1::Event,
        id: &Number,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwlr_foreign_toplevel_handle_v1::{Event as E, State as S};
        let tops = &state.platform.desk.toplevels;
        match event {
            E::Title { title } => tops.edit(id, |t| t.title = title),
            E::AppId { app_id } => tops.edit(id, |t| t.app_id = app_id),
            E::OutputEnter { output } => tops.edit(id, |t| {
                if let Some(s) = screen(&output).filter(|s| !t.screens.contains(s)) {
                    t.screens.push(s);
                }
            }),
            E::OutputLeave { output } => tops.edit(id, |t| t.screens.retain(|s| Some(*s) != screen(&output))),
            E::State { state } => tops.edit(id, |t| {
                let has = |s: S| state.as_chunks::<4>().0.iter().any(|b| u32::from_ne_bytes(*b) == s as u32);
                (t.activated, t.maximized) = (has(S::Activated), has(S::Maximized));
                (t.minimized, t.fullscreen) = (has(S::Minimized), has(S::Fullscreen));
            }),
            E::Parent { parent } => {
                tops.edit(id, |t| t.parent = parent.and_then(|p| p.data::<Number>().map(|n| n.0)));
            }
            E::Done => {
                let new = !tops.is_told(id.0);
                tops.tell(id.0);
                if new {
                    state.platform.ask_address(handle, id.0);
                }
            }
            E::Closed => {
                state.platform.desk.captures.toplevel_gone(id.0);
                tops.close(id.0);
            }
        }
    }
}

impl Dispatch<ExtForeignToplevelListV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ExtForeignToplevelListV1,
        event: ext_foreign_toplevel_list_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_foreign_toplevel_list_v1::Event::Toplevel { toplevel } = event
            && let Some(id) = toplevel.data::<Number>().map(|n| n.0)
        {
            state.platform.desk.toplevels.add(Handle::Listed(toplevel), id);
        }
    }

    event_created_child!(State, ExtForeignToplevelListV1, [
        ext_foreign_toplevel_list_v1::EVT_TOPLEVEL_OPCODE => (ExtForeignToplevelHandleV1, Number(fresh())),
    ]);
}

impl Dispatch<ExtForeignToplevelHandleV1, Number> for State {
    fn event(
        state: &mut Self,
        _: &ExtForeignToplevelHandleV1,
        event: ext_foreign_toplevel_handle_v1::Event,
        id: &Number,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_foreign_toplevel_handle_v1::Event as E;
        let tops = &state.platform.desk.toplevels;
        match event {
            E::Title { title } => tops.edit(id, |t| t.title = title),
            E::AppId { app_id } => tops.edit(id, |t| t.app_id = app_id),
            E::Identifier { identifier } => tops.edit(id, |t| t.identifier = identifier),
            E::Done => tops.tell(id.0),
            E::Closed => tops.close(id.0),
        }
    }
}
