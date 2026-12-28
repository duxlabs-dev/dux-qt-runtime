//! Draws display lists and implements windows, input and the desktop, with Rune.

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod access;
#[cfg_attr(
    not(any(target_os = "linux", target_os = "macos", windows)),
    expect(dead_code, reason = "only for windows on a screen")
)]
mod budget;
#[cfg(all(target_os = "linux", not(feature = "null-gpu")))]
mod driver;
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod elsewhere;
mod gpu;
pub mod headless;
#[cfg(any(target_os = "macos", windows))]
mod keys;
#[cfg(target_os = "macos")]
mod mac;
mod map;
#[cfg(any(target_os = "macos", windows))]
mod native_window;
mod offscreen;
#[cfg(any(target_os = "macos", windows))]
mod popup;
pub mod render;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod scroll;
mod share;
mod shelves;
pub mod text;
#[cfg(any(target_os = "macos", windows))]
mod wake;
#[cfg(target_os = "linux")]
mod wayland;
#[cfg(windows)]
mod windows;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod zoom;

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub use elsewhere::RunePlatform;
#[cfg(target_os = "macos")]
pub use mac::RunePlatform;
pub use offscreen::Offscreen;
pub use render::Cost;
#[cfg(target_os = "linux")]
pub use wayland::RunePlatform;
#[cfg(windows)]
pub use windows::RunePlatform;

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
