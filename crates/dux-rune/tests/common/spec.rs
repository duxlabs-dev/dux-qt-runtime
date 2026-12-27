//! The window that tests on macOS and Windows start from.

use dux_scene::*;

pub fn plain(title: &str, size: Size) -> WindowSpec {
    WindowSpec { title: title.into(), ..WindowSpec::new(WindowRole::Toplevel { parent: None }, size) }
}
