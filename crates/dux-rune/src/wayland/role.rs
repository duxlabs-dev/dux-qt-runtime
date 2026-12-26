//! What a surface is to the compositor: a window, a popup of one, a layer of the desktop, or a cover of the locked one.

use std::rc::Rc;

use dux_scene::{Insets, LayerSpec, Point, PopupAnchor, Rect, Size, WindowEvent, WindowState};
use rune_wayland::ext::session_lock::v1::client::{
    ext_session_lock_surface_v1::ExtSessionLockSurfaceV1, ext_session_lock_v1::ExtSessionLockV1,
};
use rune_wayland::protocol::{wl_output::WlOutput, wl_seat::WlSeat, wl_surface::WlSurface};
use rune_wayland::wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{self, Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1},
};
use rune_wayland::xdg::{
    decoration::zv1::client::zxdg_toplevel_decoration_v1::{self, Mode, ZxdgToplevelDecorationV1},
    shell::client::{
        xdg_popup::{self, XdgPopup},
        xdg_positioner::{self, ConstraintAdjustment, XdgPositioner},
        xdg_surface::{self, XdgSurface},
        xdg_toplevel::{self, XdgToplevel},
    },
};
use rune_wayland::{Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop};

use super::link::{Link, State};
use super::units;
use super::window::Of;

pub(crate) enum Role {
    Toplevel { shell: XdgSurface, top: XdgToplevel, decoration: Option<ZxdgToplevelDecorationV1> },
    Popup { shell: XdgSurface, popup: XdgPopup },
    Layer(ZwlrLayerSurfaceV1),
    Lock(ExtSessionLockSurfaceV1, ExtSessionLockV1),
}

impl Role {
    pub fn destroy(&self) {
        match self {
            Self::Toplevel { shell, top, decoration } => {
                if let Some(d) = decoration {
                    d.destroy();
                }
                top.destroy();
                shell.destroy();
            }
            Self::Popup { shell, popup } => {
                popup.destroy();
                shell.destroy();
            }
            Self::Layer(layer) => layer.destroy(),
            Self::Lock(surface, _) => surface.destroy(),
        }
    }

    pub fn ack(&self, serial: u32) {
        match self {
            Self::Toplevel { shell, .. } | Self::Popup { shell, .. } => shell.ack_configure(serial),
            Self::Layer(layer) => layer.ack_configure(serial),
            Self::Lock(surface, _) => surface.ack_configure(serial),
        }
    }

    /// Belongs to the next commit.
    pub fn set_geometry(&self, size: Size) {
        if let Self::Toplevel { shell, .. } | Self::Popup { shell, .. } = self {
            shell.set_window_geometry(0, 0, size.w as i32, size.h as i32);
        }
    }
}

/// Where the compositor is asked to put a popup.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    /// On the parent's whole surface.
    on: Rect,
    edges: u32,
    gravity: u32,
    adjustment: u32,
    size: Size,
}

impl Place {
    /// The anchor is on the parent's content, which starts at `origin` of its surface.
    pub fn new(anchor: PopupAnchor, origin: Point, size: Size) -> Self {
        let PopupAnchor { rect: r, edges, gravity, adjustment } = anchor;
        // The protocol wants it within the parent, but Qt passes gaps between the two this way and compositors take it.
        let r = units::times(r.translate(origin.x, origin.y), units::zoom());
        let on = Rect::new(r.x.round(), r.y.round(), r.w.round().max(1.0), r.h.round().max(1.0));
        Self { on, edges, gravity, adjustment, size: units::outside(size) }
    }

    /// Where that is on the parent's surface, unless the compositor has to move it to fit it on the screen.
    pub fn corner(&self) -> Point {
        let near = |bits: u32, low: u32, high: u32| match (bits & low != 0, bits & high != 0) {
            (true, false) => 0.0,
            (false, true) => 1.0,
            _ => 0.5,
        };
        let (left, right, top, bottom) = (2, 4, 1, 8);
        units::place(
            self.on.x + self.on.w * near(self.edges, left, right) - self.size.w * near(self.gravity, right, left),
            self.on.y + self.on.h * near(self.edges, top, bottom) - self.size.h * near(self.gravity, bottom, top),
        )
    }

    pub fn positioner(&self, link: &Link) -> Option<XdgPositioner> {
        let p = link.wm.as_ref()?.create_positioner(&link.qh, ());
        let side = |v: f64| v.round().max(1.0) as i32;
        p.set_size(side(self.size.w), side(self.size.h));
        p.set_anchor_rect(self.on.x as i32, self.on.y as i32, self.on.w as i32, self.on.h as i32);
        if let Ok(edge) = xdg_positioner::Anchor::try_from(corner(self.edges)) {
            p.set_anchor(edge);
        }
        if let Ok(to) = xdg_positioner::Gravity::try_from(corner(self.gravity)) {
            p.set_gravity(to);
        }
        // Quickshell's bits are the protocol's.
        p.set_constraint_adjustment(ConstraintAdjustment::from_bits_truncate(self.adjustment));
        if p.version() >= 3 {
            p.set_reactive();
        }
        Some(p)
    }
}

/// `Qt.Edges` bits to the numbers that `xdg_positioner` gives anchors and gravities alike.
fn corner(edges: u32) -> u32 {
    let across = match edges & 6 {
        2 => 1,
        4 => 2,
        _ => 0,
    };
    let down = match edges & 9 {
        1 => 1,
        8 => 2,
        _ => 0,
    };
    [[0, 3, 4], [1, 5, 7], [2, 6, 8]][down][across]
}

/// `Qt.Edges` bits to the layer shell's.
fn anchors(edges: u32) -> Anchor {
    let pairs = [(1, Anchor::Top), (2, Anchor::Left), (4, Anchor::Right), (8, Anchor::Bottom)];
    pairs.into_iter().filter(|p| edges & p.0 != 0).fold(Anchor::empty(), |all, p| all | p.1)
}

/// Whether the compositor picks the width and the height, from edge to edge.
pub(crate) fn spans(edges: u32) -> (bool, bool) {
    (edges & 6 == 6, edges & 9 == 9)
}

fn level(layer: u32) -> Layer {
    Layer::try_from(layer).unwrap_or(Layer::Top)
}

pub(crate) fn make_layer(
    link: &Link,
    shell: &ZwlrLayerShellV1,
    surface: &WlSurface,
    output: Option<&WlOutput>,
    spec: &LayerSpec,
    of: Of,
) -> ZwlrLayerSurfaceV1 {
    shell.get_layer_surface(surface, output, level(spec.layer), spec.namespace.clone(), &link.qh, of)
}

/// Compare the integer values the compositor sees, including version limits.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct LayerState {
    size: (u32, u32),
    edges: u32,
    margins: [i32; 4],
    zone: i32,
    keyboard: u32,
    layer: u32,
}

impl LayerState {
    pub fn new(on: &ZwlrLayerSurfaceV1, spec: &LayerSpec, size: Size) -> Self {
        let size = units::outside(size);
        let (across, down) = spans(spec.anchors);
        let side = |v: f64, spans: bool| if spans { 0 } else { v.round().max(1.0) as u32 };
        let Insets { left, top, right, bottom } = spec.margins;
        // Below zero the exclusive zone isn't a length.
        let k = if spec.exclusive_zone > 0 { units::zoom() } else { 1.0 };
        Self {
            size: (side(size.w, across), side(size.h, down)),
            edges: spec.anchors,
            margins: [top, right, bottom, left].map(|v| (v * units::zoom()) as i32),
            zone: (f64::from(spec.exclusive_zone) * k) as i32,
            keyboard: spec.keyboard.min(if on.version() >= 4 { 2 } else { 1 }),
            layer: if on.version() >= 2 { spec.layer } else { 0 },
        }
    }

    pub fn send(self, on: &ZwlrLayerSurfaceV1, old: Option<Self>) -> (bool, bool) {
        let old =
            old.unwrap_or(Self { size: (0, 0), edges: 0, margins: [0; 4], zone: 0, keyboard: 0, layer: self.layer });
        if self.size != old.size {
            on.set_size(self.size.0, self.size.1);
        }
        if self.edges != old.edges {
            on.set_anchor(anchors(self.edges));
        }
        if self.margins != old.margins {
            let [top, right, bottom, left] = self.margins;
            on.set_margin(top, right, bottom, left);
        }
        if self.zone != old.zone {
            on.set_exclusive_zone(self.zone);
        }
        let keyboard = self.keyboard != old.keyboard;
        if keyboard {
            on.set_keyboard_interactivity(
                KeyboardInteractivity::try_from(self.keyboard).unwrap_or(KeyboardInteractivity::None),
            );
        }
        if self.layer != old.layer {
            on.set_layer(level(self.layer));
        }
        (self != Self { keyboard: self.keyboard, ..old }, keyboard)
    }
}

pub(crate) fn make_popup(
    link: &Link,
    surface: &WlSurface,
    parent: &Role,
    place: &Place,
    grab: Option<(&WlSeat, u32)>,
    of: Of,
) -> Option<Role> {
    let shell = link.wm.as_ref()?.get_xdg_surface(surface, &link.qh, of);
    let positioner = place.positioner(link)?;
    let above = match parent {
        Role::Toplevel { shell, .. } | Role::Popup { shell, .. } => Some(shell),
        Role::Layer(_) | Role::Lock(..) => None,
    };
    let popup = shell.get_popup(above, &positioner, &link.qh, of);
    positioner.destroy();
    if let Role::Layer(layer) = parent {
        layer.get_popup(&popup);
    }
    // Only before the first commit.
    if let Some((seat, serial)) = grab {
        popup.grab(seat, serial);
    }
    Some(Role::Popup { shell, popup })
}

impl Dispatch<XdgSurface, Of> for State {
    fn event(
        state: &mut Self,
        _: &XdgSurface,
        event: xdg_surface::Event,
        of: &Of,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event
            && let Some(w) = state.platform.alive(of)
        {
            w.configured(|ask| ask.serial = Some(serial));
        }
    }
}

impl Dispatch<XdgToplevel, Of> for State {
    fn event(
        state: &mut Self,
        _: &XdgToplevel,
        event: xdg_toplevel::Event,
        of: &Of,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(w) = state.platform.alive(of) else { return };
        match event {
            xdg_toplevel::Event::Configure { width, height, states } => {
                use xdg_toplevel::State as S;
                let has = |s: S| states.as_chunks::<4>().0.iter().any(|b| u32::from_ne_bytes(*b) == s as u32);
                let state = match () {
                    () if has(S::Fullscreen) => WindowState::Fullscreen,
                    () if has(S::Maximized) => WindowState::Maximized,
                    () => WindowState::Normal,
                };
                w.configured(|ask| {
                    (ask.size, ask.state, ask.activated) = (Some((width, height)), state, has(S::Activated));
                });
            }
            xdg_toplevel::Event::Close => w.handler.event(WindowEvent::CloseRequested),
            _ => {}
        }
    }
}

impl Dispatch<XdgPopup, Of> for State {
    fn event(state: &mut Self, _: &XdgPopup, event: xdg_popup::Event, of: &Of, _: &Connection, _: &QueueHandle<Self>) {
        let Some(w) = state.platform.alive(of) else { return };
        match event {
            xdg_popup::Event::Configure { x, y, width, height } => {
                w.set_offset(units::place(x.into(), y.into()));
                w.configured(|ask| ask.size = Some((width, height)));
            }
            xdg_popup::Event::PopupDone => w.handler.event(WindowEvent::CloseRequested),
            _ => {}
        }
    }
}

impl Dispatch<ZwlrLayerSurfaceV1, Of> for State {
    fn event(
        state: &mut Self,
        _: &ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        of: &Of,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(w) = state.platform.alive(of) else { return };
        match event {
            zwlr_layer_surface_v1::Event::Configure { serial, width, height } => w.configured(|ask| {
                (ask.size, ask.serial) = (Some((width as i32, height as i32)), Some(serial));
            }),
            // Its output is gone, or the compositor has no more use for it.
            zwlr_layer_surface_v1::Event::Closed => w.end(),
            _ => {}
        }
    }
}

impl Dispatch<ZxdgToplevelDecorationV1, Of> for State {
    fn event(
        state: &mut Self,
        _: &ZxdgToplevelDecorationV1,
        event: zxdg_toplevel_decoration_v1::Event,
        of: &Of,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zxdg_toplevel_decoration_v1::Event::Configure { mode: WEnum::Value(mode) } = event
            && let Some(w) = state.platform.alive(of)
        {
            w.decorated(mode == Mode::ServerSide);
        }
    }
}

delegate_noop!(State: ignore XdgPositioner);
delegate_noop!(State: ignore ZwlrLayerShellV1);

/// The windows from this one up to the one its popups opened from.
pub(crate) fn chain(from: Rc<super::window::WlWindow>) -> impl Iterator<Item = Rc<super::window::WlWindow>> {
    std::iter::successors(Some(from), |w| w.popup_parent())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_become_corners() {
        use xdg_positioner::Anchor as A;
        let to = |edges| A::try_from(corner(edges)).unwrap();
        assert_eq!([0, 1, 2, 4, 8].map(to), [A::None, A::Top, A::Left, A::Right, A::Bottom]);
        assert_eq!([3, 5, 10, 12].map(to), [A::TopLeft, A::TopRight, A::BottomLeft, A::BottomRight]);
        // Opposite edges cancel out.
        assert_eq!([6, 7, 15].map(to), [A::None, A::Top, A::None]);
    }
}
