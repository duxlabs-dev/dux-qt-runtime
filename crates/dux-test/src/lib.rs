//! `QtTest`. The documents hold what a test calls, `session.rs` the cases of an engine and `report.rs` what is printed.

mod event;
mod picture;
pub mod report;
mod result;
pub mod session;

use dux_engine::Engine;
pub use event::HELD;

const URI: &str = "QtTest";
/// Where Qt has its own, which is where messages about them point.
const FOLDER: &str = "qrc:/qt-project.org/imports/QtTest/";

pub fn register(e: &Engine) {
    event::register(e);
    result::register(e);
    for (name, source) in [("TestCase", include_str!("TestCase.qml")), ("SignalSpy", include_str!("SignalSpy.qml"))] {
        e.register_embedded(URI, name, &format!("{FOLDER}{name}.qml"), source);
    }
}
