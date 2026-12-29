//! Linux scroll benchmark. Only this executable interposes on the two clocks.
#[cfg(target_os = "linux")]
fn main() {
    dux_qt_runtime::replay::start();
}

#[cfg(not(target_os = "linux"))]
fn main() {
    panic!("scroll needs Linux");
}

#[cfg(target_os = "linux")]
use dux_qt_runtime::replay::{monotonic_ns, wall_ns};

#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
#[path = "../../clock.rs"]
mod clock;
