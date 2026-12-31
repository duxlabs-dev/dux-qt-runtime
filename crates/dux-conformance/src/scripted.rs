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
        | "animation/loops_from.qml"
        | "animation/sequential_loops.qml"
        | "animation/spring_samples.qml"
        | "controls/material_scroll_bar_fades.qml"
        | "controls/popup_focus_taken_back.qml"
        | "controls/scroll_bar_fades.qml"
        | "controls/stack_busy_pointer.qml"
        | "controls/stack_transition.qml"
        | "controls/text_drag_threshold.qml"
        | "creation/destruction_levels.qml"
        | "creation/destruction_made.qml"
        | "grabs/app_cards.qml"
        | "grabs/app_create_area.qml"
        | "grabs/app_drop_target.qml"
        | "grabs/app_file_rows_touch.qml"
        | "grabs/app_long_press.qml"
        | "grabs/app_month.qml"
        | "grabs/app_pager_touch.qml"
        | "grabs/app_sheet.qml"
        | "grabs/app_styled_button.qml"
        | "grabs/app_swipe_rows_slanted.qml"
        | "grabs/app_tabs_touch.qml"
        | "grabs/area_cancel_hover.qml"
        | "quick/flick_flick.qml"
        | "quick/flick_pixels_over.qml"
        | "quick/flick_pixels_over_end.qml"
        | "quick/gridview_highlight_travels.qml"
        | "quick/gridview_model_edits.qml"
        | "quick/handler_drag_slanted.qml"
        | "quick/hover_gone.qml"
        | "quick/hover_while_pressed.qml"
        | "quick/layout_anchored_changes.qml"
        | "quick/layout_puts_back.qml"
        | "quick/layout_wrong_cells.qml"
        | "quick/listview_hidden_above.qml"
        | "quick/listview_hidden_rows.qml"
        | "quick/listview_highlight_comes_back.qml"
        | "quick/listview_index_and_count.qml"
        | "quick/listview_no_index.qml"
        | "quick/listview_no_size.qml"
        | "quick/listview_snap_one_far.qml"
        | "quick/listview_snap_upwards.qml"
        | "quick/listview_snap_wheel.qml"
        | "quick/listview_strict_drag.qml"
        | "quick/listview_transitions.qml"
        | "quick/mousearea_enabled_under_pointer.qml"
        | "quick/mousearea_moved_while_disabled.qml"
        | "quick/pathview_flick.qml"
        | "quick/pathview_model_edits.qml"
        | "quick/pathview_model_edits_free.qml"
        | "quick/pathview_moves.qml"
        | "quick/pathview_new_model.qml"
        | "quick/pathview_snap.qml"
        | "quick/pinch_start.qml"
        | "quick/positioner_reset_width.qml"
        | "quick/positioner_transitions.qml"
        | "quick/positioner_transitions_interrupted.qml"
        | "quick/positioner_transitions_row.qml"
        | "quick/row_end_out.qml"
        | "quick/row_end_when.qml"
        | "quick/stack_models_change.qml"
        | "quick/stack_page_shown_by_hand.qml"
        | "quick/stack_pages_come_and_go.qml"
        | "quick/stack_pages_of_a_repeater.qml"
        | "quick/tap_count.qml"
        | "quick/touch_drag_slanted.qml"
        | "quick/touch_flick_second.qml"
        | "quick/touch_velocity.qml"
        | "quick/view_counts_new_model.qml"
        | "quick/view_current_new_models.qml"
        | "quick/view_current_refilled.qml"
        | "quick/view_does_not_follow.qml"
        | "quick/view_index_before_rows_later.qml"
        | "quick/view_resized_on_its_way.qml"
        | "quick/view_resized_with_current.qml"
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
