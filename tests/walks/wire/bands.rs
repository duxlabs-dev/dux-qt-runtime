// SPDX-License-Identifier: LGPL-3.0-only
//! Reproducible six-band input for the private shell's visualiser. No audio capture.
use std::{
    io::Write,
    time::{Duration, Instant},
};
fn main() {
    let dir = std::env::var("XDG_RUNTIME_DIR").unwrap();
    assert_eq!(std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap(), format!("unix:path={dir}/bus"));
    let start = Instant::now();
    for n in 0u64..25 * 300 {
        let v = |i: u64| (n * (2 * i + 3) + i * 17).rem_euclid(160).abs_diff(80) + 10;
        if writeln!(std::io::stdout().lock(), "{};{};{};{};{};{};", v(0), v(1), v(2), v(3), v(4), v(5)).is_err() {
            break;
        }
        std::thread::sleep((start + Duration::from_millis((n + 1) * 40)).saturating_duration_since(Instant::now()));
    }
}
