use dux_rune::text::SHAPES;
use stats_alloc::{INSTRUMENTED_SYSTEM, Stats, StatsAlloc};
use std::{alloc::System, cell::Cell};
#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;
thread_local! {
    static START: Cell<Option<Stats>> = const {Cell::new(None)};
}

pub fn marker(text: &str) {
    if text.starts_with("ROWS_BEGIN ") {
        dux_engine::delegate_profile::take();
        SHAPES.set(0);
        START.set(Some(ALLOCATOR.stats()));
    } else if text.starts_with("ROWS_END ")
        && let Some(before) = START.take()
    {
        let delta = ALLOCATOR.stats() - before;
        eprintln!("ROWS_PROFILE {:?} shapes={} {delta:?}", dux_engine::delegate_profile::take(), SHAPES.take());
    }
}
