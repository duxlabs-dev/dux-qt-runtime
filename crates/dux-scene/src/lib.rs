//! The contract between the QML side and a render backend.
//!
//! `dux-quick` turns items into a [`DisplayList`] and asks a [`TextEngine`] to lay text out. `dux-rune` draws the
//! lists with Rune and implements [`Platform`]. Neither depends on the other, and this crate on neither.
//!
//! Units are logical pixels, y down. Colours are sRGB with straight alpha and blend in sRGB, as Qt Quick does.

mod buffer;
mod client;
mod damage;
pub mod desktop;
pub mod geom;
pub mod input;
pub mod list;
pub mod path;
pub mod platform;
pub mod text;
#[cfg(unix)]
mod watch;

pub use buffer::Buffer;
pub use client::*;
pub use desktop::*;
pub use geom::{Affine, Color, Insets, Point, Rect, Size};
pub use input::*;
pub use list::*;
pub use path::*;
pub use platform::*;
pub use text::*;
#[cfg(unix)]
pub use watch::*;
