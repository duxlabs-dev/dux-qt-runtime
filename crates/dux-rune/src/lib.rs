//! Draws display lists and implements windows, input and the desktop, with Rune.

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod access;
#[cfg(target_os = "linux")]
mod atspi;
#[cfg_attr(
    not(any(target_os = "linux", target_os = "macos", windows)),
    expect(dead_code, reason = "only for windows on a screen")
)]
mod budget;
#[cfg(any(windows, all(target_os = "linux", feature = "x11")))]
mod desktop;
#[cfg(all(target_os = "linux", not(feature = "null-gpu")))]
mod driver;
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod elsewhere;
mod gpu;
pub mod headless;
#[cfg(any(target_os = "macos", windows, all(target_os = "linux", feature = "x11")))]
mod keys;
#[cfg(target_os = "macos")]
mod mac;
mod map;
#[cfg(any(target_os = "macos", windows, all(target_os = "linux", feature = "x11")))]
mod native_window;
mod offscreen;
#[cfg(any(target_os = "macos", windows, all(target_os = "linux", feature = "x11")))]
mod popup;
pub mod render;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod scroll;
#[cfg(target_os = "linux")]
mod services;
mod share;
mod shelves;
#[cfg(target_os = "linux")]
mod small;
pub mod text;
#[cfg(any(target_os = "macos", windows, all(target_os = "linux", feature = "x11")))]
mod wake;
#[cfg(target_os = "linux")]
mod wayland;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod zoom;

#[cfg(windows)]
pub use desktop::RunePlatform;
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub use elsewhere::RunePlatform;
#[cfg(target_os = "macos")]
pub use mac::RunePlatform;
pub use offscreen::Offscreen;
pub use render::Cost;
#[cfg(target_os = "linux")]
pub use small::stay_small;
#[cfg(target_os = "linux")]
pub use wayland::RunePlatform;

/// Selects the window system for a graphical launch. Offscreen launches never connect to a display.
pub fn application_platform(_mode: Option<&str>) -> std::rc::Rc<dyn dux_scene::Platform> {
    #[cfg(all(target_os = "linux", feature = "x11"))]
    {
        let set = |key| std::env::var_os(key).is_some_and(|v| !v.is_empty());
        let wayland = set("WAYLAND_DISPLAY") || set("WAYLAND_SOCKET");
        let display = set("DISPLAY");
        match backend(_mode, wayland, display) {
            Backend::X11 => return desktop::RunePlatform::new(),
            Backend::TryWayland => match rune_wayland::Connection::connect_to_env() {
                Ok(conn) => return wayland::RunePlatform::with_connection(Some(conn)),
                Err(_) => return desktop::RunePlatform::new(),
            },
            Backend::Wayland => {}
        }
    }
    RunePlatform::new()
}

#[cfg(all(target_os = "linux", feature = "x11"))]
#[derive(Debug, PartialEq, Eq)]
enum Backend {
    Wayland,
    TryWayland,
    X11,
}

#[cfg(all(target_os = "linux", feature = "x11"))]
fn backend(mode: Option<&str>, wayland: bool, display: bool) -> Backend {
    let mut options = mode.unwrap_or_default().split(';').filter_map(|name| match name.split(':').next()?.trim() {
        "xcb" | "x11" => Some(Backend::X11),
        "wayland" | "wayland-egl" => Some(Backend::Wayland),
        _ => None,
    });
    match options.next() {
        Some(Backend::X11) if display || !options.any(|b| b == Backend::Wayland) => Backend::X11,
        Some(Backend::Wayland) if !options.any(|b| b == Backend::X11) => Backend::Wayland,
        _ if !display => Backend::Wayland,
        _ if wayland => Backend::TryWayland,
        _ => Backend::X11,
    }
}

#[cfg(all(test, target_os = "linux", feature = "x11"))]
mod tests {
    use super::{Backend::*, backend};
    #[test]
    fn app_display_selection() {
        assert_eq!(backend(None, true, true), TryWayland);
        assert_eq!(backend(None, true, false), Wayland);
        assert_eq!(backend(None, false, false), Wayland);
        assert_eq!(backend(None, false, true), X11);
        assert_eq!(backend(Some("wayland;xcb"), false, true), X11);
        assert_eq!(backend(Some("wayland;xcb"), true, true), TryWayland);
        assert_eq!(backend(Some("wayland"), false, true), Wayland);
        assert_eq!(backend(Some("xcb"), true, true), X11);
        assert_eq!(backend(Some("xcb;wayland"), true, false), Wayland);
        assert_eq!(backend(Some("xcb:foo;wayland"), true, true), X11);
    }
}

/// How far a press moves before it drags, as in dux-qt-runtime: Android's touch slop. With the 10 of plain Qt more
/// scrolls start as a tap.
pub const DRAG_DISTANCE: u32 = 8;

/// Loads the library that windows need, on whatever thread has time for it. The main thread would wait with it for the
/// graphics driver, as only one library is loaded at a time.
pub fn load_ahead() {
    #[cfg(target_os = "linux")]
    rune_wayland::preload();
    #[cfg(target_os = "macos")]
    mac::connect_ahead();
}
