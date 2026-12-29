//! `ListView`.

use dux_engine::{Obj, Value, class};
use dux_scene::KeyEvent;

pub use crate::keys::{KEY_DOWN, KEY_LEFT, KEY_RIGHT, KEY_UP};
use crate::views::place::Shape;
use crate::views::scroll::Axis;
use crate::views::section::VIEW_SECTION;
use crate::views::view::{ATTACHED, VIEW, step, view};

class! {
    pub LIST_VIEW "ListView": VIEW, mod list_view {
        attached: LIST_ATTACHED;
        props {
            MOVE_VELOCITY "highlightMoveVelocity": Ty::Real => Def::Num(400.0);
            RESIZE_VELOCITY "highlightResizeVelocity": Ty::Real => Def::Num(400.0);
            RESIZE_DURATION "highlightResizeDuration": Ty::Int => Def::Num(-1.0);
            SPACING "spacing": Ty::Real;
            ORIENTATION "orientation": Ty::Enum("Orientation") => Def::Num(2.0);
            SECTION "section": Ty::Group(&VIEW_SECTION), flag::READONLY | flag::CONSTANT;
            CURRENT_SECTION "currentSection": Ty::String, flag::READONLY;
            SNAP "snapMode": Ty::Enum("SnapMode");
            HEADER_POSITIONING "headerPositioning": Ty::Enum("HeaderPositioning");
            FOOTER_POSITIONING "footerPositioning": Ty::Enum("FooterPositioning");
        }
        methods {
            "incrementCurrentIndex()" => |o, _| { step(o, 1); Ok(Value::Undefined) };
            "decrementCurrentIndex()" => |o, _| { step(o, -1); Ok(Value::Undefined) };
        }
        enums {
            "Orientation" { Horizontal = 1, Vertical = 2 }
            "SnapMode" { NoSnap = 0, SnapToItem = 1, SnapOneItem = 2 }
            "HeaderPositioning" { InlineHeader = 0, OverlayHeader = 1, PullBackHeader = 2 }
            "FooterPositioning" { InlineFooter = 0, OverlayFooter = 1, PullBackFooter = 2 }
        }
    }
}

class! {
    pub LIST_ATTACHED "QQuickListViewAttached": ATTACHED, mod list_attached {
        kind: Kind::Abstract("");
    }
}

pub fn is_list(o: &Obj) -> bool {
    o.is_class(&LIST_VIEW)
}

/// The arrows along the way go from row to row.
pub fn key(o: &Obj, e: &KeyEvent) -> bool {
    let s = Shape::of(o);
    let by = match (s.axis, e.key) {
        (Axis::X, KEY_LEFT) | (Axis::Y, KEY_UP) => -1,
        (Axis::X, KEY_RIGHT) | (Axis::Y, KEY_DOWN) => 1,
        _ => return false,
    };
    let (before, wraps) = (o.num(view::CURRENT_INDEX), o.flag(view::WRAPS));
    // A key held down stops at the end.
    let ends = before + f64::from(by) * if s.reversed { -1.0 } else { 1.0 };
    if !(e.repeat && wraps && !(0.0..o.num(view::COUNT)).contains(&ends)) {
        step(o, i64::from(if s.reversed { -by } else { by }));
    }
    wraps || o.num(view::CURRENT_INDEX) != before
}
