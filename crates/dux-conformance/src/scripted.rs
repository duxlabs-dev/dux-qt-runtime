//! Each transcript runs in its own process. For synchronous cases that sample between
//! frames, let only the event loop advance time. The parent still enforces a real timeout.
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

#[allow(unsafe_code)]
#[path = "../../../tests/clock.rs"]
mod clock;

static NOW: AtomicU64 = AtomicU64::new(0);

fn monotonic_ns() -> u64 {
    NOW.load(Relaxed)
}

fn wall_ns() -> u64 {
    monotonic_ns()
}

pub struct Clock;
impl Drop for Clock {
    fn drop(&mut self) {
        NOW.store(0, Relaxed);
    }
}

pub fn start(path: &Path) -> Option<Clock> {
    let relative = path.strip_prefix(crate::root()).ok()?.to_str()?;
    match relative {
        "animation/animation_loops.qml"
        | "animation/spring_samples.qml"
        | "controls/material_scroll_bar_fades.qml"
        | "controls/scroll_bar_fades.qml"
        | "controls/stack_transition.qml"
        | "grabs/area_cancel_hover.qml"
        | "quick/gridview_model_edits.qml"
        | "quick/layout_puts_back.qml"
        | "quick/layout_wrong_cells.qml"
        | "quick/listview_no_size.qml"
        | "quick/positioner_transitions_interrupted.qml"
        | "quick/touch_velocity.qml"
        | "quick/views_show_first_and_last.qml" => {
            NOW.store(1_000_000_000_000, Relaxed);
            Some(Clock)
        }
        _ => None,
    }
}

pub fn advance(wait: Duration) -> bool {
    if monotonic_ns() == 0 {
        return false;
    }
    NOW.fetch_add(wait.as_nanos() as u64, Relaxed);
    true
}
