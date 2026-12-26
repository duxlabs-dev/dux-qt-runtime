//! What Vulkan needs of a window: libwayland's own pointers.
#![allow(unsafe_code)]

use std::ops::Deref;
use std::ptr::NonNull;

use raw_window_handle::{WaylandDisplayHandle, WaylandWindowHandle};
use rune_gpu::{Instance, Surface, SurfaceTargetUnsafe};
use rune_wayland::protocol::wl_surface::WlSurface;
use rune_wayland::{Connection, Proxy};

/// Keeps the connection for as long as the GPU draws through it.
pub(crate) struct Target {
    gpu: Surface<'static>,
    _conn: Connection,
}

impl Target {
    /// It has to go before `surface` is destroyed.
    pub fn new(instance: &Instance, conn: &Connection, surface: &WlSurface) -> Result<Self, String> {
        // Null once the surface is destroyed.
        let window = NonNull::new(surface.id().as_ptr()).ok_or("the window's surface is gone")?;
        let display = NonNull::new(conn.backend().display_ptr()).ok_or("no connection")?;
        let target = SurfaceTargetUnsafe::RawHandle {
            raw_display_handle: Some(WaylandDisplayHandle::new(display.cast()).into()),
            raw_window_handle: WaylandWindowHandle::new(window.cast()).into(),
        };
        // SAFETY: a live `wl_surface` of the connection this holds. `Live` drops this ahead of destroying it.
        let gpu = unsafe { instance.create_surface_unsafe(target) }.map_err(|e| format!("no surface: {e}"))?;
        Ok(Self { gpu, _conn: conn.clone() })
    }
}

impl Deref for Target {
    type Target = Surface<'static>;

    fn deref(&self) -> &Surface<'static> {
        &self.gpu
    }
}
