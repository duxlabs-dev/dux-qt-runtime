//! `ListView`, `GridView` and what they share: the rows in sight have items, and rows far out of it have none.

pub mod grid;
mod highlight;
pub mod list;
pub mod path;
mod place;
pub mod scroll;
mod section;
pub mod table;
mod transit;
pub(crate) mod view;

use dux_engine::{Engine, Obj};

pub fn is_view(o: &Obj) -> bool {
    o.is_class(&view::VIEW)
}

/// Scrolls to a row, to have it first in sight.
pub fn show_first(o: &Obj, index: usize) {
    view::state(o).show_first(o, index)
}

/// The items of a view that stand for rows, and which.
pub fn rows(o: &Obj) -> Vec<(usize, Obj)> {
    view::state(o).shown().iter().filter_map(|s| Some((s.index.get()?, s.item.clone()))).collect()
}

pub(crate) fn register(e: &Engine) {
    e.register(
        "QtQuick",
        &[],
        &[
            ("ItemView", &view::VIEW),
            ("ListView", &list::LIST_VIEW),
            ("GridView", &grid::GRID_VIEW),
            ("ViewSection", &section::VIEW_SECTION),
        ],
    );
    path::register(e);
    e.register("QtQuick", &[], &[("TableView", &table::TABLE), ("TreeView", &table::TREE)]);
}

#[test]
fn items_declared_in_a_view_belong_to_the_view() {
    let o = crate::fixture::create(
        "import QtQuick
Item {
        ListView { id: list; Item { id: inList } }
        GridView { id: grid; Item { id: inGrid } }
        Flickable { id: flick; Item { id: inFlick } }
        property bool found: inList.parent === list && inGrid.parent === grid
            && inFlick.parent === flick.contentItem
    }",
    );
    assert!(o.get_named("found").unwrap().truthy());
}
