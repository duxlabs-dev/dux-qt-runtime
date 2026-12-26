//! Small questions to AppKit.

use std::rc::Rc;

use dux_scene::Rect;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSBeep, NSEvent, NSEventType, NSScreen, NSView, NSWorkspace};
use objc2_foundation::{NSNumber, NSRect, NSString, NSURL, NSUserDefaults};
use objc2_quartz_core::{CACurrentMediaTime, CADisplayLink};

use super::ffi::{self, Target};
pub(crate) use crate::zoom::{times, zoom};

/// Seconds since the machine started, the clock of events and display links.
pub(crate) fn uptime() -> f64 {
    CACurrentMediaTime()
}

/// The app, on the main thread. Everything here runs there.
pub(crate) fn app() -> Option<Retained<NSApplication>> {
    MainThreadMarker::new().map(NSApplication::sharedApplication)
}

/// What rune-window leaves out of the event being handled.
#[derive(Clone, Copy, Default)]
pub(crate) struct Current {
    pub time_ms: u64,
    pub scrolls: bool,
    /// `NSEventPhase` bits, for scroll events.
    pub phase: usize,
    pub momentum: usize,
}

pub(crate) fn current_event() -> Current {
    let now = uptime();
    let event = app().and_then(|a| a.currentEvent());
    let fresh = |e: &Retained<NSEvent>| e.timestamp() > 0.0 && now - e.timestamp() <= 1.0;
    let Some(e) = event.filter(fresh) else {
        return Current { time_ms: (now * 1000.0) as u64, ..Default::default() };
    };
    let mut c = Current { time_ms: (e.timestamp() * 1000.0) as u64, ..Default::default() };
    // Other events raise when asked for these.
    if e.r#type() == NSEventType::ScrollWheel {
        c.scrolls = true;
        (c.phase, c.momentum) = (e.phase().0, e.momentumPhase().0);
    }
    c
}

pub(crate) fn dark_mode() -> bool {
    app().is_some_and(|a| a.effectiveAppearance().name().to_string().contains("Dark"))
}

/// [`dark_mode`] without AppKit's app, from what the system settings say. An app can still insist on another look.
pub(crate) fn dark_ahead() -> bool {
    let look = NSUserDefaults::standardUserDefaults().stringForKey(&NSString::from_str("AppleInterfaceStyle"));
    look.is_some_and(|s| s.to_string().contains("Dark"))
}

/// `NSApplication.isFullKeyboardAccessEnabled` in the same way.
pub(crate) fn full_keyboard_ahead() -> bool {
    NSUserDefaults::standardUserDefaults().integerForKey(&NSString::from_str("AppleKeyboardUIMode")) & 2 != 0
}

/// Puts a program started from a terminal in front, as Qt does. The newer `activate` leaves that to the app in front,
/// and a terminal doesn't give way.
#[allow(deprecated, reason = "its successor doesn't do it")]
pub(crate) fn come_forward() {
    if let Some(app) = app().filter(|a| !a.isActive()) {
        app.activateIgnoringOtherApps(true);
    }
}

pub(crate) fn double_click_ms() -> u32 {
    (NSEvent::doubleClickInterval() * 1000.0).round() as u32
}

pub(crate) fn open_url(url: &str) -> bool {
    NSURL::URLWithString(&NSString::from_str(url)).is_some_and(|u| NSWorkspace::sharedWorkspace().openURL(&u))
}

pub(crate) fn beep() {
    NSBeep();
}

/// The main screen's height, from whose top QML counts y down while AppKit counts up from its bottom.
pub(crate) fn main_height(mtm: MainThreadMarker) -> f64 {
    NSScreen::screens(mtm).firstObject().map_or(0.0, |s| s.frame().size.height)
}

pub(crate) fn screen_of_id(mtm: MainThreadMarker, display: u32) -> Option<Retained<NSScreen>> {
    NSScreen::screens(mtm).iter().find(|s| self::display(s) == Some(display))
}

/// Core Graphics' number of a screen.
pub(crate) fn display(s: &NSScreen) -> Option<u32> {
    let number = s.deviceDescription().objectForKey(&NSString::from_str("NSScreenNumber"))?;
    Some(number.downcast::<NSNumber>().ok()?.unsignedIntValue())
}

/// A screen's area without the menu bar and the Dock, in points.
pub(crate) fn free_area(display: u32) -> Option<Rect> {
    let mtm = MainThreadMarker::new()?;
    Some(from_ns(main_height(mtm), screen_of_id(mtm, display)?.visibleFrame()))
}

pub(crate) fn from_ns(main_height: f64, r: NSRect) -> Rect {
    let (o, s) = (r.origin, r.size);
    Rect::new(o.x, main_height - o.y - s.height, s.width, s.height)
}

/// Calls at each refresh of the screen a view is on, while it isn't paused.
pub(crate) struct Ticker(Retained<CADisplayLink>);

impl Ticker {
    /// `None` before macOS 14. `tick` gets the time, on [`uptime`]'s clock, at which the next frame shows.
    pub fn new(view: &NSView, tick: Rc<dyn Fn(f64, f64)>) -> Option<Self> {
        let target = Target::new(MainThreadMarker::new()?, move |link| {
            if let Some(link) = link.and_then(|l| l.downcast_ref::<CADisplayLink>()) {
                tick(link.targetTimestamp(), link.timestamp());
            }
        });
        // The link retains its target.
        ffi::display_link(view, &target).map(Self)
    }

    pub fn set_paused(&self, paused: bool) {
        self.0.setPaused(paused);
    }
}

impl Drop for Ticker {
    fn drop(&mut self) {
        self.0.invalidate();
    }
}
