//! The protocol's objects of one worker by their numbers, and what it can bind.

use rune_wayland::__bindings::Interface;
use rune_wayland::__bindings::all::*;

use super::limits;
use crate::window::Key;

/// Where the numbers of objects that the server makes begin.
pub const SERVER: u32 = 0xff00_0000;
pub const DISPLAY: u32 = 1;

/// What an object is. Those with a key have their state under it, which can be gone before the object is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Object {
    Display,
    Registry,
    Fixes,
    Callback,
    Compositor,
    Region(Key),
    Surface(Key),
    Shm,
    Pool(Key),
    Buffer(Key),
    Output(u32),
    Viewporter,
    /// Of the surface.
    Viewport(Key),
    Scales,
    Scale(Key),
    Seat,
    Pointer,
    Keyboard,
    Cursors,
    Cursor,
    Windows,
    Positioner(Key),
    Window(Key),
    Toplevel(Key),
    Popup(Key),
    Layers,
    Layer(Key),
    Transfers,
    Clipboard,
    Source(Key),
    /// The user's text, offered for the press with this number.
    Offer(u32),
    Dmabuf,
    Params(Key),
    Feedback,
}

impl Object {
    pub fn interface(self) -> &'static Interface {
        match self {
            Self::Display => &wl_display::WL_DISPLAY_DESC,
            Self::Registry => &wl_registry::WL_REGISTRY_DESC,
            Self::Fixes => &wl_fixes::WL_FIXES_DESC,
            Self::Callback => &wl_callback::WL_CALLBACK_DESC,
            Self::Compositor => &wl_compositor::WL_COMPOSITOR_DESC,
            Self::Region(_) => &wl_region::WL_REGION_DESC,
            Self::Surface(_) => &wl_surface::WL_SURFACE_DESC,
            Self::Shm => &wl_shm::WL_SHM_DESC,
            Self::Pool(_) => &wl_shm_pool::WL_SHM_POOL_DESC,
            Self::Buffer(_) => &wl_buffer::WL_BUFFER_DESC,
            Self::Output(_) => &wl_output::WL_OUTPUT_DESC,
            Self::Viewporter => &wp_viewporter::WP_VIEWPORTER_DESC,
            Self::Viewport(_) => &wp_viewport::WP_VIEWPORT_DESC,
            Self::Scales => &wp_fractional_scale_manager_v1::WP_FRACTIONAL_SCALE_MANAGER_V1_DESC,
            Self::Scale(_) => &wp_fractional_scale_v1::WP_FRACTIONAL_SCALE_V1_DESC,
            Self::Seat => &wl_seat::WL_SEAT_DESC,
            Self::Pointer => &wl_pointer::WL_POINTER_DESC,
            Self::Keyboard => &wl_keyboard::WL_KEYBOARD_DESC,
            Self::Cursors => &wp_cursor_shape_manager_v1::WP_CURSOR_SHAPE_MANAGER_V1_DESC,
            Self::Cursor => &wp_cursor_shape_device_v1::WP_CURSOR_SHAPE_DEVICE_V1_DESC,
            Self::Windows => &xdg_wm_base::XDG_WM_BASE_DESC,
            Self::Positioner(_) => &xdg_positioner::XDG_POSITIONER_DESC,
            Self::Window(_) => &xdg_surface::XDG_SURFACE_DESC,
            Self::Toplevel(_) => &xdg_toplevel::XDG_TOPLEVEL_DESC,
            Self::Popup(_) => &xdg_popup::XDG_POPUP_DESC,
            Self::Layers => &zwlr_layer_shell_v1::ZWLR_LAYER_SHELL_V1_DESC,
            Self::Layer(_) => &zwlr_layer_surface_v1::ZWLR_LAYER_SURFACE_V1_DESC,
            Self::Transfers => &wl_data_device_manager::WL_DATA_DEVICE_MANAGER_DESC,
            Self::Clipboard => &wl_data_device::WL_DATA_DEVICE_DESC,
            Self::Source(_) => &wl_data_source::WL_DATA_SOURCE_DESC,
            Self::Offer(_) => &wl_data_offer::WL_DATA_OFFER_DESC,
            Self::Dmabuf => &zwp_linux_dmabuf_v1::ZWP_LINUX_DMABUF_V1_DESC,
            Self::Params(_) => &zwp_linux_buffer_params_v1::ZWP_LINUX_BUFFER_PARAMS_V1_DESC,
            Self::Feedback => &zwp_linux_dmabuf_feedback_v1::ZWP_LINUX_DMABUF_FEEDBACK_V1_DESC,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub object: Object,
    pub version: u32,
}

/// Numbers are dense, as `libwayland` has them: a new one is the next, or that of an object that is gone.
pub struct Objects {
    /// From 1 on.
    client: Vec<Option<Entry>>,
    server: Vec<Option<Entry>>,
    count: usize,
}

impl Objects {
    pub fn new() -> Self {
        let display = Entry { object: Object::Display, version: 1 };
        Self { client: vec![Some(display)], server: Vec::new(), count: 1 }
    }

    pub fn get(&self, id: u32) -> Option<Entry> {
        let (list, at) = if id >= SERVER { (&self.server, id - SERVER) } else { (&self.client, id.checked_sub(1)?) };
        list.get(at as usize).copied().flatten()
    }

    /// Those of one kind, with their versions.
    pub fn all(&self, object: Object) -> Vec<(u32, u32)> {
        let entries = (1..).zip(&self.client).filter_map(|(id, entry)| Some((id, (*entry)?)));
        entries.filter(|(_, entry)| entry.object == object).map(|(id, entry)| (id, entry.version)).collect()
    }

    pub fn is_full(&self) -> bool {
        self.count >= limits::OBJECTS
    }

    /// False if the worker can't have this number now.
    pub fn insert(&mut self, id: u32, entry: Entry) -> bool {
        let Some(at) = id.checked_sub(1).filter(|_| id < SERVER).map(|at| at as usize) else { return false };
        if at == self.client.len() {
            self.client.push(Some(entry));
        } else {
            match self.client.get_mut(at) {
                Some(place @ None) => *place = Some(entry),
                _ => return false,
            }
        }
        self.count += 1;
        true
    }

    /// An object that the server makes. The number of them has to be looked after by whoever calls this.
    pub fn add(&mut self, entry: Entry) -> u32 {
        self.count += 1;
        let at = self.server.iter().position(Option::is_none).unwrap_or(self.server.len());
        if at == self.server.len() {
            self.server.push(None);
        }
        self.server[at] = Some(entry);
        SERVER + at as u32
    }

    pub fn remove(&mut self, id: u32) -> Option<Entry> {
        let (list, at) =
            if id >= SERVER { (&mut self.server, id - SERVER) } else { (&mut self.client, id.checked_sub(1)?) };
        let entry = list.get_mut(at as usize)?.take()?;
        self.count -= 1;
        Some(entry)
    }
}

/// What is offered to every worker, each by its place from 1 on.
pub const ALWAYS: [(u32, Object); 9] = [
    (6, Object::Compositor),
    (1, Object::Shm),
    (9, Object::Seat),
    (3, Object::Transfers),
    (6, Object::Windows),
    (1, Object::Viewporter),
    (1, Object::Scales),
    (1, Object::Cursors),
    (1, Object::Fixes),
];
/// With the names they have as globals. Only for workers that may use them.
pub const LAYERS: (u32, u32, Object) = (10, 4, Object::Layers);
pub const DMABUF: (u32, u32, Object) = (11, 4, Object::Dmabuf);
/// Outputs come and go, each with a name of its own from this one on.
pub const OUTPUTS: u32 = 12;
pub const OUTPUT_VERSION: u32 = 4;

/// The version a request came with, which the tables of rune-wayland don't say.
pub fn since(interface: &Interface, opcode: u16) -> u32 {
    macro_rules! table {
        ($($module:ident $desc:ident { $($opcode:ident $since:ident)+ })+) => {
            match interface.name {
                $(name if name == $module::$desc.name => match opcode {
                    $($module::$opcode => $module::$since,)+
                    _ => 1,
                },)+
                _ => 1,
            }
        };
    }
    table! {
        wl_compositor WL_COMPOSITOR_DESC { REQ_RELEASE_OPCODE REQ_RELEASE_SINCE }
        wl_shm WL_SHM_DESC { REQ_RELEASE_OPCODE REQ_RELEASE_SINCE }
        wl_surface WL_SURFACE_DESC {
            REQ_SET_BUFFER_TRANSFORM_OPCODE REQ_SET_BUFFER_TRANSFORM_SINCE
            REQ_SET_BUFFER_SCALE_OPCODE REQ_SET_BUFFER_SCALE_SINCE
            REQ_DAMAGE_BUFFER_OPCODE REQ_DAMAGE_BUFFER_SINCE
            REQ_OFFSET_OPCODE REQ_OFFSET_SINCE
            REQ_GET_RELEASE_OPCODE REQ_GET_RELEASE_SINCE
        }
        wl_seat WL_SEAT_DESC { REQ_RELEASE_OPCODE REQ_RELEASE_SINCE }
        wl_pointer WL_POINTER_DESC { REQ_RELEASE_OPCODE REQ_RELEASE_SINCE }
        wl_keyboard WL_KEYBOARD_DESC { REQ_RELEASE_OPCODE REQ_RELEASE_SINCE }
        wl_output WL_OUTPUT_DESC { REQ_RELEASE_OPCODE REQ_RELEASE_SINCE }
        wl_data_device_manager WL_DATA_DEVICE_MANAGER_DESC { REQ_RELEASE_OPCODE REQ_RELEASE_SINCE }
        wl_data_device WL_DATA_DEVICE_DESC { REQ_RELEASE_OPCODE REQ_RELEASE_SINCE }
        wl_data_source WL_DATA_SOURCE_DESC { REQ_SET_ACTIONS_OPCODE REQ_SET_ACTIONS_SINCE }
        wl_data_offer WL_DATA_OFFER_DESC {
            REQ_FINISH_OPCODE REQ_FINISH_SINCE
            REQ_SET_ACTIONS_OPCODE REQ_SET_ACTIONS_SINCE
        }
        xdg_positioner XDG_POSITIONER_DESC {
            REQ_SET_REACTIVE_OPCODE REQ_SET_REACTIVE_SINCE
            REQ_SET_PARENT_SIZE_OPCODE REQ_SET_PARENT_SIZE_SINCE
            REQ_SET_PARENT_CONFIGURE_OPCODE REQ_SET_PARENT_CONFIGURE_SINCE
        }
        xdg_popup XDG_POPUP_DESC { REQ_REPOSITION_OPCODE REQ_REPOSITION_SINCE }
        wl_fixes WL_FIXES_DESC { REQ_ACK_GLOBAL_REMOVE_OPCODE REQ_ACK_GLOBAL_REMOVE_SINCE }
        zwlr_layer_shell_v1 ZWLR_LAYER_SHELL_V1_DESC { REQ_DESTROY_OPCODE REQ_DESTROY_SINCE }
        zwlr_layer_surface_v1 ZWLR_LAYER_SURFACE_V1_DESC {
            REQ_SET_LAYER_OPCODE REQ_SET_LAYER_SINCE
            REQ_SET_EXCLUSIVE_EDGE_OPCODE REQ_SET_EXCLUSIVE_EDGE_SINCE
        }
        zwp_linux_dmabuf_v1 ZWP_LINUX_DMABUF_V1_DESC {
            REQ_GET_DEFAULT_FEEDBACK_OPCODE REQ_GET_DEFAULT_FEEDBACK_SINCE
            REQ_GET_SURFACE_FEEDBACK_OPCODE REQ_GET_SURFACE_FEEDBACK_SINCE
        }
        zwp_linux_buffer_params_v1 ZWP_LINUX_BUFFER_PARAMS_V1_DESC {
            REQ_CREATE_IMMED_OPCODE REQ_CREATE_IMMED_SINCE
            REQ_SET_SAMPLING_DEVICE_OPCODE REQ_SET_SAMPLING_DEVICE_SINCE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The newest request the table has is that of the interface's version, or the table misses some.
    #[test]
    fn requests_newer_than_a_worker_asked_for_are_known() {
        let newest = |interface: &Interface| (0..interface.requests.len()).map(|at| since(interface, at as u16)).max();
        assert_eq!(newest(&wl_surface::WL_SURFACE_DESC), Some(7));
        assert_eq!(newest(&wl_shm::WL_SHM_DESC), Some(2));
        assert_eq!(newest(&xdg_positioner::XDG_POSITIONER_DESC), Some(3));
        assert_eq!(newest(&zwp_linux_dmabuf_v1::ZWP_LINUX_DMABUF_V1_DESC), Some(4));
        assert_eq!(since(&wl_surface::WL_SURFACE_DESC, wl_surface::REQ_COMMIT_OPCODE), 1);
    }
}
