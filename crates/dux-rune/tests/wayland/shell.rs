//! The compositor's popups, layers, blur and activation.

use std::sync::Mutex;

use wayland_protocols::ext::background_effect::v1::server::{
    ext_background_effect_manager_v1::{self, Capability, ExtBackgroundEffectManagerV1},
    ext_background_effect_surface_v1::{self, ExtBackgroundEffectSurfaceV1},
};
use wayland_protocols::xdg::{
    activation::v1::server::{
        xdg_activation_token_v1::{self, XdgActivationTokenV1},
        xdg_activation_v1::{self, XdgActivationV1},
    },
    shell::server::{
        xdg_popup::{self, XdgPopup},
        xdg_positioner::{self, Anchor, Gravity, XdgPositioner},
    },
};
use wayland_protocols_wlr::layer_shell::v1::server::{
    zwlr_layer_shell_v1::{self, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{self, ZwlrLayerSurfaceV1},
};
use wayland_server::protocol::{wl_output::WlOutput, wl_surface::WlSurface};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, WEnum};

use super::server::{Server, global};

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Place {
    pub size: (i32, i32),
    pub on: [i32; 4],
    pub anchor: Option<Anchor>,
    pub gravity: Option<Gravity>,
    pub adjustment: u32,
}

pub struct Popup {
    pub wl: XdgPopup,
    pub parent: Option<WlSurface>,
    pub place: Place,
    pub moves: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Panel {
    pub size: (u32, u32),
    pub anchors: u32,
    pub margins: [i32; 4],
    pub zone: i32,
    pub keyboard: u32,
    pub level: u32,
}

pub struct Layer {
    pub wl: ZwlrLayerSurfaceV1,
    pub output: Option<WlOutput>,
    pub panel: Panel,
    told: Option<(u32, u32)>,
    closed: bool,
    pub setters: u32,
}

pub fn globals(h: &DisplayHandle) {
    h.create_global::<Server, ZwlrLayerShellV1, _>(4, ());
    h.create_global::<Server, ExtBackgroundEffectManagerV1, _>(1, ());
    h.create_global::<Server, XdgActivationV1, _>(1, ());
}

impl Server {
    /// Popups have no names of their own: the first is `popup0`.
    pub fn add_popup(&mut self, wl: &WlSurface, popup: XdgPopup, parent: Option<WlSurface>, at: &XdgPositioner) {
        let count = self.surfaces.values().filter(|s| s.popup.is_some()).count();
        let place = *at.data::<Mutex<Place>>().expect("a place").lock().unwrap();
        let s = self.surface(wl);
        s.title = format!("popup{count}");
        s.popup = Some(Popup { wl: popup, parent, place, moves: 0 });
    }

    pub fn place_popup(&mut self, wl: &WlSurface) {
        let serial = self.next();
        let s = self.surface(wl);
        let p = s.popup.as_ref().expect("a popup");
        p.wl.configure(p.place.on[0], p.place.on[1], p.place.size.0, p.place.size.1);
        s.shell.as_ref().expect("its xdg_surface").configure(serial);
    }

    pub fn commit_shell(&mut self, wl: &WlSurface) {
        let serial = self.next();
        let s = self.surface(wl);
        if let Some(layer) = &mut s.layer {
            let (w, h) = layer.panel.size;
            let [top, right, bottom, left] = layer.panel.margins;
            let filled = |v: u32, all: i32| if v == 0 { all as u32 } else { v };
            let size = (filled(w, 2000 - left - right), filled(h, 1000 - top - bottom));
            if layer.told.replace(size) != Some(size) {
                layer.wl.configure(serial, size.0, size.1);
            }
        }
        if s.popup.is_none() || std::mem::replace(&mut s.configured, true) {
            return;
        }
        let parent = s.popup.as_ref().and_then(|p| p.parent.clone());
        if !parent.is_some_and(|p| self.surface(&p).shown.is_some()) {
            self.errors.insert("a popup of a parent that doesn't show".into());
        }
        self.place_popup(wl);
    }

    /// As when its output goes. What the client asks of it from now on is nothing to the compositor.
    pub fn close_panel(&mut self, title: &str) {
        let on = self.surfaces.values_mut().find(|s| s.title == title).and_then(|s| s.layer.as_mut());
        let layer = on.expect("a panel");
        layer.closed = true;
        layer.wl.closed();
    }

    fn remove_popup(&mut self, wl: &WlSurface) {
        if self.surfaces.values().any(|s| s.popup.as_ref().is_some_and(|p| p.parent.as_ref() == Some(wl))) {
            self.errors.insert("a popup destroyed before its own".into());
        }
        self.surface(wl).popup = None;
    }
}

global!(ZwlrLayerShellV1, XdgActivationV1);

impl GlobalDispatch<ExtBackgroundEffectManagerV1, ()> for Server {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<ExtBackgroundEffectManagerV1>,
        _: &(),
        init: &mut DataInit<'_, Self>,
    ) {
        init.init(new, ()).capabilities(Capability::Blur);
    }
}

impl Dispatch<ExtBackgroundEffectManagerV1, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ExtBackgroundEffectManagerV1,
        r: ext_background_effect_manager_v1::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let ext_background_effect_manager_v1::Request::GetBackgroundEffect { id, surface } = r {
            init.init(id, surface);
        }
    }
}

impl Dispatch<ExtBackgroundEffectSurfaceV1, WlSurface> for Server {
    fn request(
        s: &mut Self,
        _: &Client,
        _: &ExtBackgroundEffectSurfaceV1,
        r: ext_background_effect_surface_v1::Request,
        wl: &WlSurface,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        use ext_background_effect_surface_v1::Request as R;
        match r {
            R::SetBlurRegion { region } => {
                let r = region.map(|r| s.regions[&r.id().protocol_id()].clone());
                s.surface(wl).blur = r;
            }
            R::Destroy => s.surface(wl).blur = None,
            _ => {}
        }
    }
}

impl Dispatch<XdgActivationV1, ()> for Server {
    fn request(
        s: &mut Self,
        _: &Client,
        _: &XdgActivationV1,
        r: xdg_activation_v1::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        match r {
            xdg_activation_v1::Request::GetActivationToken { id } => {
                init.init(id, Mutex::default());
            }
            xdg_activation_v1::Request::Activate { token, surface } => s.surface(&surface).tokens.push(token),
            _ => {}
        }
    }
}

impl Dispatch<XdgActivationTokenV1, Mutex<u32>> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        token: &XdgActivationTokenV1,
        r: xdg_activation_token_v1::Request,
        by: &Mutex<u32>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        match r {
            xdg_activation_token_v1::Request::SetSerial { serial, .. } => *by.lock().unwrap() = serial,
            xdg_activation_token_v1::Request::Commit => token.done(format!("by {}", by.lock().unwrap())),
            _ => {}
        }
    }
}

impl Dispatch<XdgPositioner, Mutex<Place>> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &XdgPositioner,
        r: xdg_positioner::Request,
        place: &Mutex<Place>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        use xdg_positioner::Request as R;
        let mut p = place.lock().unwrap();
        match r {
            R::SetSize { width, height } => p.size = (width, height),
            R::SetAnchorRect { x, y, width, height } => p.on = [x, y, width, height],
            R::SetAnchor { anchor: WEnum::Value(a) } => p.anchor = Some(a),
            R::SetGravity { gravity: WEnum::Value(g) } => p.gravity = Some(g),
            R::SetConstraintAdjustment { constraint_adjustment } => p.adjustment = constraint_adjustment.into(),
            _ => {}
        }
    }
}

impl Dispatch<XdgPopup, WlSurface> for Server {
    fn request(
        s: &mut Self,
        _: &Client,
        popup: &XdgPopup,
        r: xdg_popup::Request,
        wl: &WlSurface,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        match r {
            xdg_popup::Request::Grab { serial, .. } => {
                if s.surface(wl).configured {
                    s.errors.insert("a grab after the first commit".into());
                }
                s.surface(wl).grabs.push(("popup", serial, 0));
            }
            xdg_popup::Request::Reposition { positioner, token } => {
                let place = *positioner.data::<Mutex<Place>>().expect("a place").lock().unwrap();
                let p = s.surface(wl).popup.as_mut().expect("a popup");
                (p.place, p.moves) = (place, p.moves + 1);
                popup.repositioned(token);
                s.place_popup(wl);
            }
            xdg_popup::Request::Destroy => s.remove_popup(wl),
            _ => {}
        }
    }
}

impl Dispatch<ZwlrLayerShellV1, ()> for Server {
    fn request(
        s: &mut Self,
        _: &Client,
        _: &ZwlrLayerShellV1,
        r: zwlr_layer_shell_v1::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        use zwlr_layer_shell_v1::Request as R;
        let R::GetLayerSurface { id, surface, output, layer, namespace } = r else { return };
        let wl = init.init(id, surface.clone());
        let panel = Panel { level: layer.into(), ..Panel::default() };
        let on = s.surface(&surface);
        on.title = namespace;
        on.layer = Some(Layer { wl, output, panel, told: None, closed: false, setters: 0 });
    }
}

impl Dispatch<ZwlrLayerSurfaceV1, WlSurface> for Server {
    fn request(
        s: &mut Self,
        _: &Client,
        _: &ZwlrLayerSurfaceV1,
        r: zwlr_layer_surface_v1::Request,
        wl: &WlSurface,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        use zwlr_layer_surface_v1::Request as R;
        match r {
            R::AckConfigure { serial } => return s.surface(wl).acked = serial,
            R::GetPopup { popup } => {
                if s.surface(wl).layer.as_ref().is_none_or(|l| l.closed) {
                    return;
                }
                let above = popup.data::<WlSurface>().expect("a surface").clone();
                return s.surface(&above).popup.as_mut().expect("a popup").parent = Some(wl.clone());
            }
            R::Destroy => return s.surface(wl).layer = None,
            _ => {}
        }
        let layer = s.surface(wl).layer.as_mut().expect("a layer");
        layer.setters += 1;
        let panel = &mut layer.panel;
        match r {
            R::SetSize { width, height } => panel.size = (width, height),
            R::SetAnchor { anchor } => panel.anchors = anchor.into(),
            R::SetExclusiveZone { zone } => panel.zone = zone,
            R::SetMargin { top, right, bottom, left } => panel.margins = [top, right, bottom, left],
            R::SetKeyboardInteractivity { keyboard_interactivity } => panel.keyboard = keyboard_interactivity.into(),
            R::SetLayer { layer } => panel.level = layer.into(),
            _ => {}
        }
    }
}
