//! Windows of a worker's own on the screens.

use rune_wayland::__bindings::all::{zwlr_layer_shell_v1, zwlr_layer_surface_v1};

use super::objects::Object;
use super::xdg::{Configures, Role};
use super::{Call, Done, Server, fresh, limits, wrong};
use crate::window::{Key, Layer, WindowEvent};

/// The edges, each a bit.
const TOP: u32 = 1;
const BOTTOM: u32 = 2;
const LEFT: u32 = 4;
const RIGHT: u32 = 8;
const OVERLAY: u32 = 3;

pub struct LayerWindow {
    id: u32,
    pub surface: Key,
    /// Another one each time it is shown again.
    pub window: Key,
    /// Nothing of it is shown, and never again.
    pub closed: bool,
    /// Among those the worker can have so many of.
    counted: bool,
    /// The user interface knows it.
    pub told: bool,
    pub mapped: bool,
    /// The last commit had a buffer.
    shown: bool,
    pending: Layer,
    current: Layer,
    configures: Configures,
    size: (i32, i32),
}

/// What the shell passes on to its own compositor as the window's namespace.
fn clean(namespace: String) -> String {
    let allowed = |byte: u8| byte.is_ascii_alphanumeric() || b"_:-".contains(&byte);
    if (1..=limits::NAMESPACE).contains(&namespace.len()) && namespace.bytes().all(allowed) {
        namespace
    } else {
        "plugin".into()
    }
}

fn bound(value: i32, low: i32) -> i32 {
    value.clamp(low, limits::BUFFER_AXIS)
}

impl Server {
    pub(super) fn layers(&mut self, call: &mut Call) -> Done {
        if call.opcode != zwlr_layer_shell_v1::REQ_GET_LAYER_SURFACE_OPCODE {
            return Ok(());
        }
        let (id, surface, output) = (call.uint()?, call.surface(&self.objects)?, call.object(&self.objects)?);
        let (layer, namespace) = (call.uint()?, clean(call.text()?));
        let key = Key(fresh());
        let Some(target) = self.surfaces.get_mut(&surface) else { return Ok(()) };
        if target.role.is_some() {
            return call.wrong(zwlr_layer_shell_v1::Error::Role, "the surface already has a role");
        }
        if target.attached {
            return call.wrong(zwlr_layer_shell_v1::Error::AlreadyConstructed, "the surface already has a buffer");
        }
        if layer > OVERLAY {
            return call.wrong(zwlr_layer_shell_v1::Error::InvalidLayer, "not a layer");
        }
        target.role = Some(Role::Layer(key));
        self.create(id, Object::Layer(key), call.version)?;
        let screen = match output {
            Some(Object::Output(name)) => self.outputs.iter().find(|output| output.name == name),
            _ => None,
        };
        let state = Layer {
            screen: screen.map(|output| output.screen.name.clone()),
            namespace,
            size: (0, 0),
            anchor: 0,
            exclusive_zone: 0,
            margins: [0; 4],
            keyboard: 0,
            layer,
        };
        // It named a screen that has gone since.
        let lost = output.is_some() && screen.is_none();
        let counted = self.layers.values().filter(|layer| layer.counted).count() < limits::LAYER_SURFACES;
        let window = LayerWindow {
            id,
            surface,
            window: Key(fresh()),
            closed: false,
            counted,
            told: false,
            mapped: false,
            shown: false,
            pending: state.clone(),
            current: state,
            configures: Configures::default(),
            size: (0, 0),
        };
        self.layers.insert(key, window);
        if lost || !counted {
            self.close_layer(key);
        }
        Ok(())
    }

    pub(super) fn layer(&mut self, key: Key, call: &mut Call) -> Done {
        use zwlr_layer_surface_v1::Error;

        let Some(layer) = self.layers.get_mut(&key) else { return Ok(()) };
        let pending = &mut layer.pending;
        match call.opcode {
            zwlr_layer_surface_v1::REQ_SET_SIZE_OPCODE => {
                let side = |value: u32| value.min(limits::BUFFER_AXIS as u32) as i32;
                pending.size = (side(call.uint()?), side(call.uint()?));
            }
            zwlr_layer_surface_v1::REQ_SET_ANCHOR_OPCODE => {
                pending.anchor = call.uint()?;
                if pending.anchor > TOP | BOTTOM | LEFT | RIGHT {
                    return call.wrong(Error::InvalidAnchor, "not an anchor");
                }
            }
            zwlr_layer_surface_v1::REQ_SET_EXCLUSIVE_ZONE_OPCODE => pending.exclusive_zone = bound(call.int()?, -1),
            zwlr_layer_surface_v1::REQ_SET_MARGIN_OPCODE => {
                for margin in &mut pending.margins {
                    *margin = bound(call.int()?, -limits::BUFFER_AXIS);
                }
            }
            zwlr_layer_surface_v1::REQ_SET_KEYBOARD_INTERACTIVITY_OPCODE => {
                pending.keyboard = call.uint()?;
                // On demand came with version 4.
                if pending.keyboard > if call.version >= 4 { 2 } else { 1 } {
                    return call.wrong(Error::InvalidKeyboardInteractivity, "not a keyboard interactivity");
                }
            }
            zwlr_layer_surface_v1::REQ_SET_LAYER_OPCODE => {
                pending.layer = call.uint()?;
                if pending.layer > OVERLAY {
                    return call.wrong(zwlr_layer_shell_v1::Error::InvalidLayer, "not a layer");
                }
            }
            zwlr_layer_surface_v1::REQ_ACK_CONFIGURE_OPCODE => layer.configures.acknowledge(call.uint()?),
            zwlr_layer_surface_v1::REQ_GET_POPUP_OPCODE => {
                // One on a window the shell doesn't show never shows either.
                let parent = (!layer.closed).then_some(layer.window);
                if let Some(Object::Popup(popup)) = call.object(&self.objects)?
                    && self.is_adoptable(popup)
                {
                    self.put_popup(popup, parent);
                }
            }
            zwlr_layer_surface_v1::REQ_DESTROY_OPCODE => {
                let surface = layer.surface;
                self.window_gone(Role::Layer(key));
                self.layers.remove(&key);
                self.role_gone(surface);
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn close_layer(&mut self, key: Key) {
        let Some(layer) = self.layers.get_mut(&key) else { return };
        if std::mem::replace(&mut layer.closed, true) {
            return;
        }
        let surface = layer.surface;
        self.out.event(layer.id, zwlr_layer_surface_v1::EVT_CLOSED_OPCODE).done();
        self.window_gone(Role::Layer(key));
        self.clear(surface);
    }

    /// Those on a screen that isn't there any more.
    pub(super) fn close_lost_layers(&mut self) {
        let there = |name: &String| self.outputs.iter().any(|output| output.screen.name == *name);
        let lost =
            self.layers.iter().filter(|(_, layer)| layer.current.screen.as_ref().is_some_and(|name| !there(name)));
        for key in lost.map(|(key, _)| *key).collect::<Vec<_>>() {
            self.close_layer(key);
        }
    }

    pub(super) fn resize_layer(&mut self, window: Key, size: (i32, i32)) {
        let serial = self.next_serial();
        let size = (bound(size.0, 1), bound(size.1, 1));
        let Some(layer) = self.layers.values_mut().find(|layer| layer.window == window) else { return };
        if !layer.told || (layer.configures.sent && layer.size == size) {
            return;
        }
        layer.size = size;
        layer.configures.add(serial);
        let event = self.out.event(layer.id, zwlr_layer_surface_v1::EVT_CONFIGURE_OPCODE);
        event.uint(serial).int(size.0).int(size.1).done();
    }

    pub(super) fn before_layer_commit(&mut self, key: Key, attaches: bool) -> Done {
        use zwlr_layer_surface_v1::Error;

        // It may not have heard yet that it was closed.
        let Some(layer) = self.layers.get(&key).filter(|layer| !layer.closed) else { return Ok(()) };
        if attaches && !layer.configures.acknowledged {
            let text = "a buffer was attached before the first configure was acknowledged";
            return wrong(layer.id, Error::InvalidSurfaceState, text);
        }
        let Layer { size, anchor, .. } = layer.pending;
        let held = |edges: u32| anchor & edges == edges;
        if (size.0 == 0 && !held(LEFT | RIGHT)) || (size.1 == 0 && !held(TOP | BOTTOM)) {
            return wrong(layer.id, Error::InvalidSize, "a size of zero needs both anchors of its axis");
        }
        Ok(())
    }

    pub(super) fn after_layer_commit(&mut self, key: Key, attached: bool) -> Done {
        let Some(layer) = self.layers.get_mut(&key).filter(|layer| !layer.closed) else { return Ok(()) };
        let changed = layer.current != layer.pending;
        layer.current.clone_from(&layer.pending);
        if attached {
            layer.shown = true;
        } else if std::mem::take(&mut layer.shown) {
            // Taking its buffer away takes it back to before its first commit. The next one without a buffer asks for it
            // to be shown again.
            layer.configures = Configures::default();
            self.window_gone(Role::Layer(key));
            if let Some(layer) = self.layers.get_mut(&key) {
                layer.window = Key(fresh());
            }
            return Ok(());
        }
        let (window, surface, state) = (layer.window, layer.surface, layer.current.clone());
        if layer.told {
            if changed {
                self.say(WindowEvent::LayerChanged { window, layer: state });
            }
            return Ok(());
        }
        // The shell opens a window for it.
        layer.told = true;
        self.count(limits::COMMITS_PER_WINDOW)?;
        self.know(surface);
        self.say(WindowEvent::Layer { window, surface, layer: state });
        Ok(())
    }

    pub(super) fn show_layer(&mut self, key: Key, surface: Key, has: bool) -> Done {
        let Some(layer) = self.layers.get_mut(&key).filter(|layer| layer.told) else { return Ok(()) };
        let window = layer.window;
        let changes = std::mem::replace(&mut layer.mapped, has) != has;
        if !has && !changes {
            return Ok(());
        }
        let screen = layer.current.screen.clone();
        self.tell_content(surface);
        if changes {
            // Without one the shell says where it is, maybe before this.
            if screen.is_some() {
                self.enter(surface, screen.as_deref());
            }
            self.mapped(window, surface, has);
        }
        if has { self.show_popups(window) } else { Ok(()) }
    }
}
