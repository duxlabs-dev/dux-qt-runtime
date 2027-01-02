//! Windows and popups.

use std::collections::VecDeque;

use rune_wayland::__bindings::all::{xdg_popup, xdg_positioner, xdg_surface, xdg_toplevel, xdg_wm_base};

use super::objects::Object;
use super::{Call, Done, Server, fresh, limits, wrong};
use crate::launch::SURFACE_APP_ID;
use crate::window::{Area, Key, Placement, WindowEvent};

/// Configures that weren't acknowledged yet. One that never does doesn't get to grow this.
const UNACKNOWLEDGED: usize = 32;

/// What a surface is used as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Window(Key),
    Layer(Key),
}

/// The configures a surface was sent.
#[derive(Default)]
pub struct Configures {
    waiting: VecDeque<u32>,
    pub sent: bool,
    pub acknowledged: bool,
}

impl Configures {
    pub fn add(&mut self, serial: u32) {
        if self.waiting.len() >= UNACKNOWLEDGED {
            self.waiting.pop_front();
        }
        self.waiting.push_back(serial);
        self.sent = true;
    }

    /// Covers those sent before it too.
    pub fn acknowledge(&mut self, serial: u32) {
        if let Some(at) = self.waiting.iter().position(|waiting| *waiting == serial) {
            self.waiting.drain(..=at);
            self.acknowledged = true;
        }
    }
}

/// An `xdg_surface`. It can't go before what it is.
pub struct Window {
    id: u32,
    surface: Key,
    part: Option<Part>,
    configures: Configures,
    /// The last commit had a buffer.
    shown: bool,
}

#[derive(Clone, Copy)]
enum Part {
    Toplevel(Key),
    Popup(Key),
}

pub struct Toplevel {
    id: u32,
    version: u32,
    window: Key,
    surface: Key,
    title: String,
    /// By its application id until it is first shown, and from then on.
    floating: bool,
    settled: bool,
    bounds: Bounds,
    pending_bounds: Bounds,
    requested: (i32, i32),
    activated: bool,
    /// The user interface knows it.
    told: bool,
    /// The user interface said which size it has, or that it won't show it. No configure is sent before that, so that the
    /// worker never draws at a size that is wrong.
    answered: bool,
    mapped: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Bounds {
    minimum: (i32, i32),
    maximum: (i32, i32),
}

pub struct Popup {
    id: u32,
    window: Key,
    pub surface: Key,
    /// The window it is on.
    pub parent: Option<Key>,
    /// It said that it is on none, and can yet be taken by a layer.
    adoptable: bool,
    placement: Placement,
    dismissed: bool,
    told: bool,
    mapped: bool,
    shown_before: bool,
    /// The serial of the press it wants the keyboard for.
    grab: Option<u32>,
    /// The user interface was told that it does.
    grabs: bool,
}

fn is_complete(placement: &Placement) -> bool {
    placement.size.0 > 0 && placement.anchor_rect.width > 0
}

/// Where it goes if there is room, in its parent's coordinates.
fn place(placement: &Placement) -> (i32, i32) {
    // -1 for the top or the left, 1 for the bottom or the right, 0 for neither. The numbers of `anchor`, and of `gravity`.
    let sides = |value: u32| match value {
        1 => (0, -1),
        2 => (0, 1),
        3 => (-1, 0),
        4 => (1, 0),
        5 => (-1, -1),
        6 => (-1, 1),
        7 => (1, -1),
        8 => (1, 1),
        _ => (0, 0),
    };
    let along = |start: i32, length: i32, side: i32, size: i32, gravity: i32| {
        let point = start + [0, length / 2, length][(side + 1) as usize];
        point - [size, size / 2, 0][(gravity + 1) as usize]
    };
    let (anchor, gravity, rect) = (sides(placement.anchor), sides(placement.gravity), placement.anchor_rect);
    (
        along(rect.x, rect.width, anchor.0, placement.size.0, gravity.0) + placement.offset.0,
        along(rect.y, rect.height, anchor.1, placement.size.1, gravity.1) + placement.offset.1,
    )
}

impl Server {
    pub(super) fn windows(&mut self, call: &mut Call) -> Done {
        match call.opcode {
            xdg_wm_base::REQ_CREATE_POSITIONER_OPCODE => {
                let key = Key(fresh());
                self.create(call.uint()?, Object::Positioner(key), call.version)?;
                self.positioners.insert(key, Placement::default());
            }
            xdg_wm_base::REQ_GET_XDG_SURFACE_OPCODE => {
                let (id, surface) = (call.uint()?, call.surface(&self.objects)?);
                let key = Key(fresh());
                let Some(target) = self.surfaces.get_mut(&surface) else { return Ok(()) };
                if target.role.is_some() {
                    return call.wrong(xdg_wm_base::Error::Role, "the surface already has a role");
                }
                if target.attached {
                    return call.wrong(xdg_wm_base::Error::InvalidSurfaceState, "the surface already has a buffer");
                }
                target.role = Some(Role::Window(key));
                self.create(id, Object::Window(key), call.version)?;
                let window = Window { id, surface, part: None, configures: Configures::default(), shown: false };
                self.windows.insert(key, window);
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn positioner(&mut self, key: Key, call: &mut Call) -> Done {
        let Some(placement) = self.positioners.get_mut(&key) else { return Ok(()) };
        let invalid = xdg_positioner::Error::InvalidInput;
        let far = |value: i32| value.clamp(-limits::BUFFER_AXIS, limits::BUFFER_AXIS);
        match call.opcode {
            xdg_positioner::REQ_DESTROY_OPCODE => {
                self.positioners.remove(&key);
            }
            xdg_positioner::REQ_SET_SIZE_OPCODE => {
                let (width, height) = (call.int()?, call.int()?);
                if width <= 0 || height <= 0 {
                    return call.wrong(invalid, "size must be positive");
                }
                placement.size = (width.min(limits::POPUP_AXIS), height.min(limits::POPUP_AXIS));
            }
            xdg_positioner::REQ_SET_ANCHOR_RECT_OPCODE => {
                let (x, y, width, height) = (call.int()?, call.int()?, call.int()?, call.int()?);
                if width < 0 || height < 0 {
                    return call.wrong(invalid, "anchor rect is negative");
                }
                // An empty one is a point, for which the shell takes one pixel.
                let (width, height) = (far(width).max(1), far(height).max(1));
                placement.anchor_rect = Area { x: far(x), y: far(y), width, height };
            }
            xdg_positioner::REQ_SET_ANCHOR_OPCODE => {
                placement.anchor = call.uint()?;
                if placement.anchor > xdg_positioner::Anchor::BottomRight.into() {
                    return call.wrong(invalid, "not an anchor");
                }
            }
            xdg_positioner::REQ_SET_GRAVITY_OPCODE => {
                placement.gravity = call.uint()?;
                if placement.gravity > xdg_positioner::Gravity::BottomRight.into() {
                    return call.wrong(invalid, "not a gravity");
                }
            }
            xdg_positioner::REQ_SET_CONSTRAINT_ADJUSTMENT_OPCODE => placement.adjustment = call.uint()? & 0x3f,
            xdg_positioner::REQ_SET_OFFSET_OPCODE => {
                let near = |value: i32| value.clamp(-limits::POPUP_OFFSET, limits::POPUP_OFFSET);
                placement.offset = (near(call.int()?), near(call.int()?));
            }
            _ => {}
        }
        Ok(())
    }

    fn placement(&self, call: &mut Call) -> Done<Option<Placement>> {
        let Some(Object::Positioner(key)) = call.object(&self.objects)? else { return Ok(None) };
        Ok(self.positioners.get(&key).filter(|placement| is_complete(placement)).copied())
    }

    pub(super) fn window(&mut self, key: Key, call: &mut Call) -> Done {
        let Some(window) = self.windows.get_mut(&key) else { return Ok(()) };
        let surface = window.surface;
        match call.opcode {
            xdg_surface::REQ_DESTROY_OPCODE => {
                if window.part.is_some() {
                    let code = xdg_surface::Error::DefunctRoleObject;
                    return call.wrong(code, "the role object must be destroyed first");
                }
                self.windows.remove(&key);
                self.role_gone(surface);
            }
            xdg_surface::REQ_ACK_CONFIGURE_OPCODE => window.configures.acknowledge(call.uint()?),
            xdg_surface::REQ_GET_TOPLEVEL_OPCODE | xdg_surface::REQ_GET_POPUP_OPCODE => {
                if window.part.is_some() || !self.surfaces.contains_key(&surface) {
                    return call.wrong(xdg_surface::Error::AlreadyConstructed, "already has a role");
                }
                let (part, id) = (Key(fresh()), call.uint()?);
                if call.opcode == xdg_surface::REQ_GET_POPUP_OPCODE {
                    return self.add_popup(key, surface, part, id, call);
                }
                window.part = Some(Part::Toplevel(part));
                self.create(id, Object::Toplevel(part), call.version)?;
                let toplevel = Toplevel {
                    id,
                    version: call.version,
                    window: key,
                    surface,
                    title: String::new(),
                    floating: false,
                    settled: false,
                    bounds: Bounds::default(),
                    pending_bounds: Bounds::default(),
                    requested: (0, 0),
                    activated: false,
                    told: false,
                    answered: false,
                    mapped: false,
                };
                self.toplevels.insert(part, toplevel);
            }
            // Where the window is in its surface is of no use here.
            _ => {}
        }
        Ok(())
    }

    fn add_popup(&mut self, window: Key, surface: Key, key: Key, id: u32, call: &mut Call) -> Done {
        let parent = call.object(&self.objects)?;
        let Some(placement) = self.placement(call)? else {
            let code = xdg_wm_base::Error::InvalidPositioner;
            return call.wrong(code, "the positioner has no size or no anchor rect");
        };
        self.count(limits::COMMITS_PER_WINDOW)?;
        self.create(id, Object::Popup(key), call.version)?;
        if let Some(window) = self.windows.get_mut(&window) {
            window.part = Some(Part::Popup(key));
        }
        let popup = Popup {
            id,
            window,
            surface,
            parent: None,
            adoptable: parent.is_none(),
            placement,
            dismissed: false,
            told: false,
            mapped: false,
            shown_before: false,
            grab: None,
            grabs: false,
        };
        self.popups.insert(key, popup);
        // A popup of a popup has nowhere to go: only what is on a window is shown, or on a layer, which says so itself
        // after this.
        let parent = match parent {
            Some(Object::Window(parent)) => self.windows.get(&parent).and_then(|parent| parent.part),
            _ => None,
        };
        if let Some(Part::Toplevel(parent)) = parent {
            self.put_popup(key, Some(parent));
        } else if !self.popups.get(&key).is_some_and(|popup| popup.adoptable) || self.windows_hidden {
            self.dismiss(key);
        }
        Ok(())
    }

    /// On a window, or nowhere.
    pub(super) fn put_popup(&mut self, key: Key, parent: Option<Key>) {
        let open = self.popups.values().filter(|popup| popup.parent.is_some() && popup.parent == parent).count();
        let Some(popup) = self.popups.get_mut(&key).filter(|popup| popup.parent.is_none()) else { return };
        popup.adoptable = false;
        if parent.is_some() && open < limits::POPUPS {
            popup.parent = parent;
            if !self.windows_hidden {
                return;
            }
        }
        self.dismiss(key);
    }

    pub(super) fn is_adoptable(&self, key: Key) -> bool {
        self.popups.get(&key).is_some_and(|popup| popup.adoptable && !popup.dismissed)
    }

    pub(super) fn dismiss(&mut self, key: Key) {
        let Some(popup) = self.popups.get_mut(&key) else { return };
        if std::mem::replace(&mut popup.dismissed, true) {
            return;
        }
        let (surface, told) = (popup.surface, std::mem::take(&mut popup.told));
        self.out.event(popup.id, xdg_popup::EVT_POPUP_DONE_OPCODE).done();
        self.empty(surface);
        if told {
            self.say(WindowEvent::Gone { window: key });
        }
    }

    /// Those on one window, or all.
    pub(super) fn dismiss_popups(&mut self, parent: Option<Key>) {
        let on = |popup: &Popup| parent.is_none() || popup.parent == parent;
        let popups: Vec<Key> = self.popups.iter().filter(|(_, popup)| on(popup)).map(|(key, _)| *key).collect();
        for key in popups {
            self.dismiss(key);
        }
    }

    pub(super) fn toplevel(&mut self, key: Key, call: &mut Call) -> Done {
        let Some(toplevel) = self.toplevels.get_mut(&key) else { return Ok(()) };
        let bounds = |call: &mut Call| -> Done<(i32, i32)> {
            let bound = |value: i32| value.clamp(0, limits::BUFFER_AXIS);
            Ok((bound(call.int()?), bound(call.int()?)))
        };
        match call.opcode {
            xdg_toplevel::REQ_SET_MIN_SIZE_OPCODE => toplevel.pending_bounds.minimum = bounds(call)?,
            xdg_toplevel::REQ_SET_MAX_SIZE_OPCODE => toplevel.pending_bounds.maximum = bounds(call)?,
            xdg_toplevel::REQ_SET_APP_ID_OPCODE if !toplevel.settled => {
                let id = call.text()?;
                toplevel.floating = !id.is_empty() && id != SURFACE_APP_ID;
            }
            xdg_toplevel::REQ_SET_TITLE_OPCODE => {
                let title: String = call.text()?.chars().take(limits::TITLE).collect();
                if title == toplevel.title {
                    return Ok(());
                }
                // The item that shows the window finds it by this name, and opens its popups again.
                let popups = self.popups.values().filter(|popup| popup.parent == Some(key)).count() as u32;
                self.count(1 + popups * limits::COMMITS_PER_WINDOW)?;
                let Some(toplevel) = self.toplevels.get_mut(&key) else { return Ok(()) };
                toplevel.title.clone_from(&title);
                if toplevel.told {
                    self.say(WindowEvent::Title { window: key, title });
                }
            }
            xdg_toplevel::REQ_DESTROY_OPCODE => {
                let (window, surface) = (toplevel.window, toplevel.surface);
                self.window_gone(Role::Window(window));
                self.toplevels.remove(&key);
                self.part_gone(window, surface);
            }
            // The shell's windows aren't the worker's to move, or to make as large as the screen.
            _ => {}
        }
        Ok(())
    }

    /// The surface can be used for something else, and has to begin from nothing for that.
    fn part_gone(&mut self, window: Key, surface: Key) {
        if let Some(window) = self.windows.get_mut(&window) {
            window.part = None;
            window.configures = Configures::default();
            window.shown = false;
        }
        self.clear(surface);
    }

    pub(super) fn popup(&mut self, key: Key, call: &mut Call) -> Done {
        let Some(popup) = self.popups.get_mut(&key) else { return Ok(()) };
        match call.opcode {
            xdg_popup::REQ_DESTROY_OPCODE => {
                let (window, surface) = (popup.window, popup.surface);
                self.window_gone(Role::Window(window));
                self.popups.remove(&key);
                self.part_gone(window, surface);
            }
            xdg_popup::REQ_GRAB_OPCODE => {
                let (_, serial) = (call.next()?, call.uint()?);
                // Before it is shown, as the protocol has it. The shell's own popup takes the grab.
                if self.surfaces.get(&popup.surface).is_some_and(|surface| surface.attached) {
                    return Ok(());
                }
                popup.grab = Some(serial);
                // Only in answer to a click or a key the worker was just given: a popup that takes the keyboard and the
                // pointer isn't a worker's to bring up at a time of its choosing.
                if self.seat.press(serial).is_none() {
                    self.dismiss(key);
                }
            }
            _ => {
                let Some(placement) = self.placement(call)? else { return Ok(()) };
                let token = call.uint()?;
                let Some(popup) = self.popups.get_mut(&key).filter(|popup| !popup.dismissed) else { return Ok(()) };
                popup.placement = placement;
                self.out.event(popup.id, xdg_popup::EVT_REPOSITIONED_OPCODE).uint(token).done();
                if popup.told {
                    self.count(1)?;
                    self.say(WindowEvent::PopupMoved { window: key, placement });
                }
                self.configure_popup(key);
            }
        }
        Ok(())
    }

    /// The user interface is told that a window isn't there any more, if it knew it.
    pub(super) fn window_gone(&mut self, role: Role) {
        let surface = match role {
            Role::Window(window) => self.windows.get(&window).map(|window| window.surface),
            Role::Layer(layer) => self.layers.get(&layer).map(|layer| layer.surface),
        };
        let known = match role {
            Role::Window(window) => match self.windows.get(&window).and_then(|window| window.part) {
                Some(Part::Toplevel(key)) => self
                    .toplevels
                    .get_mut(&key)
                    .map(|toplevel| (key, std::mem::take(&mut toplevel.told), &mut toplevel.mapped)),
                Some(Part::Popup(key)) => {
                    self.popups.get_mut(&key).map(|popup| (key, std::mem::take(&mut popup.told), &mut popup.mapped))
                }
                None => None,
            },
            Role::Layer(layer) => self
                .layers
                .get_mut(&layer)
                .map(|layer| (layer.window, std::mem::take(&mut layer.told), &mut layer.mapped)),
        };
        let Some((window, told, mapped)) = known else { return };
        *mapped = false;
        self.dismiss_popups(Some(window));
        if let Some(surface) = surface {
            self.empty(surface);
        }
        if told {
            self.say(WindowEvent::Gone { window });
        }
    }

    /// Whether something of the surface can be seen, now or once it has contents.
    pub(super) fn is_live(&self, surface: Key) -> bool {
        match self.surfaces.get(&surface).and_then(|surface| surface.role) {
            Some(Role::Window(window)) => match self.windows.get(&window).and_then(|window| window.part) {
                Some(Part::Toplevel(_)) => true,
                Some(Part::Popup(popup)) => self.popups.get(&popup).is_some_and(|popup| !popup.dismissed),
                None => false,
            },
            Some(Role::Layer(layer)) => self.layers.get(&layer).is_some_and(|layer| !layer.closed),
            None => false,
        }
    }

    /// Whether the worker may commit this as it is.
    pub(super) fn before_commit(&mut self, surface: Key, attaches: bool) -> Done {
        match self.surfaces.get(&surface).and_then(|surface| surface.role) {
            Some(Role::Window(window)) => match self.windows.get(&window) {
                Some(window) if attaches && !window.configures.acknowledged => wrong(
                    window.id,
                    xdg_surface::Error::UnconfiguredBuffer,
                    "a buffer was attached before the first configure was acknowledged",
                ),
                _ => Ok(()),
            },
            Some(Role::Layer(layer)) => self.before_layer_commit(layer, attaches),
            None => Ok(()),
        }
    }

    /// Answers a commit as the protocol has it. What is shown follows in [`Self::show`], maybe later.
    pub(super) fn after_commit(&mut self, surface: Key) -> Done {
        let Some(target) = self.surfaces.get(&surface) else { return Ok(()) };
        let (role, attached) = (target.role, target.attached);
        let key = match role {
            Some(Role::Window(key)) => key,
            Some(Role::Layer(layer)) => return self.after_layer_commit(layer, attached),
            None => return Ok(()),
        };
        let Some(window) = self.windows.get_mut(&key) else { return Ok(()) };
        if std::mem::replace(&mut window.shown, attached) && !attached {
            // Taking the buffer away takes the surface back to before its first configure.
            window.configures = Configures::default();
            match window.part {
                // They have nothing to be on any more, also if what it had was never drawn to its end.
                Some(Part::Toplevel(key)) => self.dismiss_popups(Some(key)),
                // What it is shown with next doesn't answer that press.
                Some(Part::Popup(key)) => {
                    if let Some(popup) = self.popups.get_mut(&key) {
                        popup.grab = None;
                    }
                }
                None => {}
            }
        }
        let Some(window) = self.windows.get_mut(&key) else { return Ok(()) };
        let first = !attached && !window.configures.sent;
        match window.part {
            Some(Part::Toplevel(key)) => {
                self.toplevel_committed(key)?;
                if first && self.toplevels.get(&key).is_some_and(|toplevel| toplevel.answered) {
                    self.configure_toplevel(key, true);
                }
            }
            Some(Part::Popup(key)) if first => {
                // Nothing took it in before it asked to be shown.
                if self.is_adoptable(key) {
                    self.put_popup(key, None);
                }
                self.configure_popup(key);
            }
            _ => {}
        }
        Ok(())
    }

    fn toplevel_committed(&mut self, key: Key) -> Done {
        let Some(toplevel) = self.toplevels.get_mut(&key) else { return Ok(()) };
        let first = !std::mem::replace(&mut toplevel.told, true);
        let (surface, title, bounds) = (toplevel.surface, toplevel.title.clone(), toplevel.pending_bounds);
        let bounded = std::mem::replace(&mut toplevel.bounds, bounds) != bounds;
        let Bounds { minimum, maximum } = bounds;
        if first {
            self.know(surface);
            self.say(WindowEvent::Toplevel { window: key, surface, title, minimum, maximum });
        } else if bounded {
            self.say(WindowEvent::SizeBounds { window: key, minimum, maximum });
        }
        Ok(())
    }

    /// Those that were ready before the window they are on had something to be on.
    pub(super) fn show_popups(&mut self, parent: Key) -> Done {
        let waiting = self.popups.values().filter(|popup| popup.parent == Some(parent) && !popup.told);
        for surface in waiting.map(|popup| popup.surface).collect::<Vec<_>>() {
            self.show(surface)?;
        }
        Ok(())
    }

    fn configure_toplevel(&mut self, key: Key, first: bool) {
        let serial = self.next_serial();
        let Some(toplevel) = self.toplevels.get(&key) else { return };
        let Some(window) = self.windows.get_mut(&toplevel.window).filter(|window| first || window.configures.sent)
        else {
            return;
        };
        if first && toplevel.version >= xdg_toplevel::EVT_WM_CAPABILITIES_SINCE {
            self.out.event(toplevel.id, xdg_toplevel::EVT_WM_CAPABILITIES_OPCODE).array(&[]).done();
        }
        let mut states: Vec<u8> = Vec::new();
        let mut add = |state: xdg_toplevel::State| states.extend(u32::from(state).to_ne_bytes());
        if toplevel.activated {
            add(xdg_toplevel::State::Activated);
        }
        // Tells a window the shell sizes that its size isn't its own to choose.
        if !toplevel.floating && toplevel.requested != (0, 0) {
            add(xdg_toplevel::State::Maximized);
        }
        let (width, height) = toplevel.requested;
        let event = self.out.event(toplevel.id, xdg_toplevel::EVT_CONFIGURE_OPCODE);
        event.int(width).int(height).array(&states).done();
        self.out.event(window.id, xdg_surface::EVT_CONFIGURE_OPCODE).uint(serial).done();
        window.configures.add(serial);
    }

    fn configure_popup(&mut self, key: Key) {
        let serial = self.next_serial();
        let Some(popup) = self.popups.get(&key).filter(|popup| !popup.dismissed) else { return };
        let Some(window) = self.windows.get_mut(&popup.window) else { return };
        let ((x, y), (width, height)) = (place(&popup.placement), popup.placement.size);
        let event = self.out.event(popup.id, xdg_popup::EVT_CONFIGURE_OPCODE);
        event.int(x).int(y).int(width).int(height).done();
        self.out.event(window.id, xdg_surface::EVT_CONFIGURE_OPCODE).uint(serial).done();
        window.configures.add(serial);
    }

    /// Tells the user interface what there is to show of a surface, and of the window it is if that comes or goes with it.
    pub(super) fn show(&mut self, surface: Key) -> Done {
        let Some(target) = self.surfaces.get(&surface) else { return Ok(()) };
        let has = target.has_picture();
        match target.role {
            Some(Role::Window(window)) => match self.windows.get(&window).and_then(|window| window.part) {
                Some(Part::Toplevel(key)) => self.show_toplevel(key, surface, has),
                Some(Part::Popup(key)) => self.show_popup(key, surface, has),
                None => Ok(()),
            },
            Some(Role::Layer(layer)) => self.show_layer(layer, surface, has),
            None => Ok(()),
        }
    }

    fn show_toplevel(&mut self, key: Key, surface: Key, has: bool) -> Done {
        let Some(toplevel) = self.toplevels.get_mut(&key) else { return Ok(()) };
        let changes = std::mem::replace(&mut toplevel.mapped, has) != has;
        if !has && !changes {
            return Ok(());
        }
        let first = has && !std::mem::replace(&mut toplevel.settled, true);
        if toplevel.floating && first {
            self.say(WindowEvent::Floating { window: key });
        }
        if self.toplevels.get(&key).is_some_and(|toplevel| toplevel.floating) && has && changes {
            self.count(limits::COMMITS_PER_WINDOW)?;
        }
        self.tell_content(surface);
        if changes {
            self.mapped(key, surface, has);
        }
        if has { self.show_popups(key) } else { Ok(()) }
    }

    pub(super) fn mapped(&mut self, window: Key, surface: Key, mapped: bool) {
        self.say(WindowEvent::Mapped { window, mapped });
        if mapped { self.come_out(surface) } else { self.leave(surface) }
    }

    fn show_popup(&mut self, key: Key, surface: Key, has: bool) -> Done {
        let Some(popup) = self.popups.get(&key).filter(|popup| !popup.dismissed) else { return Ok(()) };
        let Some(parent) = popup.parent.filter(|parent| self.is_seen(*parent)) else { return Ok(()) };
        let Some(popup) = self.popups.get_mut(&key) else { return Ok(()) };
        let changes = std::mem::replace(&mut popup.mapped, has) != has;
        if !has && !changes {
            return Ok(());
        }
        // Held back until long after the press, or shown a second time, it doesn't answer one.
        let grab = if changes { popup.grab.take() } else { None };
        let (again, placement) = (std::mem::replace(&mut popup.shown_before, true), popup.placement);
        let first = !std::mem::replace(&mut popup.told, true);
        if changes && has && again {
            // The shell opens a window for it again. The first one was counted when it was made.
            self.count(limits::COMMITS_PER_WINDOW)?;
        }
        if first {
            self.know(surface);
            self.say(WindowEvent::Popup { window: key, surface, parent, placement });
        }
        self.tell_content(surface);
        if changes {
            let press = grab.filter(|_| has).and_then(|serial| self.seat.press(serial));
            let Some(popup) = self.popups.get_mut(&key) else { return Ok(()) };
            if std::mem::replace(&mut popup.grabs, press.is_some()) || press.is_some() {
                self.say(WindowEvent::PopupGrab { window: key, press });
            }
            self.mapped(key, surface, has);
        }
        Ok(())
    }

    /// A window whose contents the worker just took off counts as seen no more, also if the user interface is yet to hear.
    fn is_seen(&self, key: Key) -> bool {
        let has_contents = |window| self.windows.get(&window).is_some_and(|window| window.shown);
        self.toplevels.get(&key).is_some_and(|toplevel| toplevel.mapped && has_contents(toplevel.window))
            || self.layers.values().any(|layer| layer.window == key && layer.mapped)
    }

    /// The user interface knows a surface from now on.
    pub(super) fn know(&mut self, surface: Key) {
        if let Some(surface) = self.surfaces.get_mut(&surface) {
            surface.told = true;
        }
    }

    pub(super) fn role_gone(&mut self, surface: Key) {
        if let Some(surface) = self.surfaces.get_mut(&surface) {
            surface.role = None;
        }
        self.clear(surface);
    }

    pub(super) fn resize(&mut self, key: Key, size: Option<(i32, i32)>) {
        let size = size.filter(|(width, height)| *width > 0 && *height > 0).unwrap_or_default();
        let size = (size.0.min(limits::BUFFER_AXIS), size.1.min(limits::BUFFER_AXIS));
        let Some(toplevel) = self.toplevels.get_mut(&key).filter(|toplevel| toplevel.told) else { return };
        let first = !std::mem::replace(&mut toplevel.answered, true);
        if std::mem::replace(&mut toplevel.requested, size) != size || first {
            self.configure_toplevel(key, first);
        }
    }

    pub(super) fn activate(&mut self, key: Key, activated: bool) {
        let Some(toplevel) = self.toplevels.get_mut(&key) else { return };
        if std::mem::replace(&mut toplevel.activated, activated) != activated {
            self.configure_toplevel(key, false);
        }
    }

    /// The shell won't show a window any more, which the worker may do something about.
    pub(super) fn close(&mut self, key: Key) {
        if let Some(toplevel) = self.toplevels.get_mut(&key).filter(|toplevel| toplevel.told) {
            self.out.event(toplevel.id, xdg_toplevel::EVT_CLOSE_OPCODE).done();
            // A worker that waits for its first configure would do nothing else until then.
            if !std::mem::replace(&mut toplevel.answered, true) {
                self.configure_toplevel(key, true);
            }
        } else if self.popups.contains_key(&key) {
            self.dismiss(key);
        } else if let Some(layer) = self.layers.iter().find(|(_, layer)| layer.window == key).map(|(key, _)| *key) {
            self.close_layer(layer);
        }
    }

    pub(super) fn hide_windows(&mut self, hidden: bool) {
        self.windows_hidden = hidden;
        if hidden {
            // Mapped or not: one that waits for its first contents would come up later.
            self.dismiss_popups(None);
        }
    }
}
