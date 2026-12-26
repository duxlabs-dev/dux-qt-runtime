//! Event counts for tests/files/delegates.qml. Compiled only in the diagnostic build.
use std::cell::RefCell;

#[derive(Debug, Default)]
pub struct Counts {
    pub objects: usize,
    pub destroyed: usize,
    pub attached: usize,
    pub groups: usize,
    pub connections: usize,
    pub readers: usize,
    pub qml_handlers: usize,
    pub aliases: usize,
    pub native_handlers: usize,
    pub js_handlers: usize,
    pub item_callbacks: usize,
    pub item_dependencies: usize,
    pub implicit_components: usize,
    pub ownership_visits: usize,
    pub forwards: usize,
    pub evaluations: usize,
    pub first: usize,
    pub repeated: usize,
    pub display_lists: usize,
}

thread_local! {
    static COUNTS: RefCell<Counts> = RefCell::default();
}

pub fn count(f: impl FnOnce(&mut Counts)) {
    COUNTS.with_borrow_mut(f);
}

pub fn take() -> Counts {
    COUNTS.with(RefCell::take)
}
