//! A program that ends in its first frame, which AppKit's own start isn't done with by then.

use std::rc::Rc;
use std::time::Instant;

use dux_rune::application_platform;
use dux_scene::*;

use super::spec::plain;

/// What [`run`] quits with.
pub const QUIT: i32 = 7;

/// Quits or panics in the first frame.
pub fn run(panics: bool) -> i32 {
    let platform = application_platform(Some("wayland;xcb"));
    #[cfg(target_os = "linux")]
    assert_eq!(platform.plugin_name(), "xcb");
    platform.clone().run(Box::new(Brief { platform, panics }))
}

struct Brief {
    platform: Rc<dyn Platform>,
    panics: bool,
}

impl App for Brief {
    fn start(&mut self) {
        let handler = Ends { platform: self.platform.clone(), panics: self.panics };
        self.platform.open(plain("brief", Size::new(160.0, 90.0)), Rc::new(handler)).expect("a window").show();
    }

    fn wake(&mut self) {}

    fn deadline(&self) -> Option<Instant> {
        None
    }

    fn event(&mut self, _: AppEvent) {}
}

struct Ends {
    platform: Rc<dyn Platform>,
    panics: bool,
}

impl WindowHandler for Ends {
    fn frame(&self, _: Instant) -> Option<Frame> {
        assert!(!self.panics, "a panic on purpose");
        self.platform.exit(QUIT);
        None
    }

    fn input(&self, _: InputEvent) -> bool {
        false
    }

    fn event(&self, _: WindowEvent) {}
}
