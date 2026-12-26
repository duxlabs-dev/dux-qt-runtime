//! What the controls are to assistive technology, as recorded from Qt.

use dux_engine::{Class, Engine, Obj, Slot};
use dux_quick::access::{FIELD, Nature, role, set_nature, set_nature_of};
use dux_quick::text::text;
use dux_scene::{AccessNode, AccessRange, without_mnemonic};

use crate::buttons::{self, b};
use crate::combo::{self, cb};
use crate::control::{self, group_box, page};
use crate::popup::{self, dialog, tip};
use crate::ranges::{self, double, spin};
use crate::scroll::{self, bar};
use crate::{navigation, pages};

const fn plain(role: fn(&Obj) -> u32) -> Nature {
    Nature { role, ..Nature::PLAIN }
}

const BUTTON: Nature = Nature {
    role: |o| if o.read(b::CHECKABLE).truthy() { role::CHECK_BOX } else { role::BUTTON },
    describe: button,
    press: Some(press),
    relay: |o| o.read(b::ACTION).as_object(),
    ..Nature::PLAIN
};

static CONTROL: Nature = Nature::PLAIN;
static ANY_BUTTON: Nature = BUTTON;
static CHECK: Nature = Nature { role: |_| role::CHECK_BOX, ..BUTTON };
static RADIO: Nature = Nature { role: |_| role::RADIO_BUTTON, ..BUTTON };
static ROW: Nature = Nature { role: |_| role::LIST_ITEM, ..BUTTON };
static TAB: Nature = Nature { role: |_| role::PAGE_TAB, ..BUTTON };
static MENU_ITEM: Nature = Nature { role: |_| role::MENU_ITEM, ..BUTTON };
static PANE: Nature = plain(|_| role::PANE);
static PAGE: Nature = Nature { describe: |o, n| n.name = text(o, page::TITLE), ..plain(|_| role::PANE) };
static FRAME: Nature = plain(|_| role::BORDER);
static GROUP_BOX: Nature = Nature { describe: |o, n| n.name = text(o, group_box::TITLE), ..plain(|_| role::GROUPING) };
static BUTTON_BOX: Nature = plain(|_| role::GROUPING);
static TOOL_BAR: Nature = plain(|_| role::TOOL_BAR);
static TABS: Nature = plain(|_| role::PAGE_TAB_LIST);
static STACK: Nature = plain(|_| role::LAYERED_PANE);
static SEPARATOR: Nature = plain(|_| role::SEPARATOR);
static INDICATOR: Nature = plain(|_| role::INDICATOR);
static PROGRESS: Nature = plain(|_| role::PROGRESS_BAR);
static SLIDER: Nature = plain(|_| role::SLIDER);
static DIAL: Nature = plain(|_| role::DIAL);
static MENU: Nature = Nature { role: |_| role::POPUP_MENU, ..POPUP_LIKE };
static MENU_BAR: Nature = plain(|_| role::MENU_BAR);
static MENU_BAR_ITEM: Nature = Nature { role: |_| role::MENU_BAR, ..BUTTON };
const POPUP_LIKE: Nature = Nature { describe: popup_like, above: true, ..plain(|_| role::DIALOG) };
static POPUP: Nature = POPUP_LIKE;
static DIALOG: Nature = Nature {
    describe: |o, n| {
        popup_like(o, n);
        n.name = text(o, dialog::TITLE);
    },
    ..POPUP_LIKE
};
static TIP: Nature = Nature {
    role: |_| role::TOOL_TIP,
    describe: |o, n| {
        popup_like(o, n);
        n.name = text(o, tip::TEXT);
    },
    ..POPUP_LIKE
};
static SPIN: Nature =
    Nature { describe: |o, n| n.editable = o.read(spin::EDITABLE).truthy(), ..plain(|_| role::SPIN_BOX) };
static COMBO: Nature = Nature {
    describe: |o, n| {
        n.name = text(o, cb::DISPLAY);
        n.editable = o.read(cb::EDITABLE).truthy();
    },
    ..plain(|_| role::COMBO_BOX)
};
static SCROLL_BAR: Nature = Nature {
    describe: scroll_bar,
    step: Some(scroll::step),
    set_value: Some(|o, v| {
        let room = 1.0 - o.num(bar::SIZE);
        o.set(bar::POSITION, (v / 100.0 * room).clamp(0.0, room.max(0.0)));
    }),
    ..plain(|_| role::SCROLL_BAR)
};
static LABEL: Nature = Nature {
    describe: |o, n| {
        n.name = o.read(text::TEXT).to_string();
        n.read_only = n.role == role::STATIC_TEXT;
    },
    ..plain(|_| role::STATIC_TEXT)
};
static HINTED: Nature = Nature {
    describe: |o, n| {
        (FIELD.describe)(o, n);
        if let Some(hint) = o.ty().slot(dux_engine::Atom::new("placeholderText")) {
            n.description = o.read(hint).to_string();
        }
    },
    ..plain(|_| role::EDITABLE_TEXT)
};

fn text(o: &Obj, slot: Slot) -> String {
    without_mnemonic(&o.read(slot).text())
}

fn popup_like(o: &Obj, n: &mut AccessNode) {
    n.modal = o.read(popup::popup::MODAL).truthy();
}

fn button(o: &Obj, n: &mut AccessNode) {
    n.name = text(o, b::TEXT);
    n.checkable = o.read(b::CHECKABLE).truthy();
    n.checked = n.checkable && o.read(b::CHECKED).truthy();
}

pub(crate) fn press(o: &Obj) {
    buttons::click(o, false);
}

/// From 0 to 100 of the way it can go.
fn scroll_bar(o: &Obj, n: &mut AccessNode) {
    let [size, position, step] = [bar::SIZE, bar::POSITION, bar::STEP].map(|s| o.read(s).number());
    let part = |v: f64| if size < 1.0 { v / (1.0 - size) * 100.0 } else { 0.0 };
    n.range = Some(AccessRange {
        value: Some(part(position)),
        min: Some(0.0),
        max: Some(if size < 1.0 { 100.0 } else { 0.0 }),
        step: Some(part(step)),
    });
}

pub fn register(e: &Engine) {
    const {
        assert!(spin::EDITABLE == double::EDITABLE);
    }
    let classes: [(&'static Class, &'static Nature); 37] = [
        (&control::CONTROL, &CONTROL),
        (&control::PANE, &PANE),
        (&control::PAGE, &PAGE),
        (&control::FRAME, &FRAME),
        (&control::GROUP_BOX, &GROUP_BOX),
        (&control::TOOL_BAR, &TOOL_BAR),
        (&buttons::ABSTRACT, &ANY_BUTTON),
        (&buttons::DELAY, &CHECK),
        (&buttons::CHECK, &CHECK),
        (&buttons::SWITCH, &CHECK),
        (&buttons::RADIO, &RADIO),
        (&buttons::TAB, &TAB),
        (&buttons::DELEGATE, &ROW),
        (&buttons::SWITCH_DELEGATE, &ROW),
        (&ranges::PROGRESS, &PROGRESS),
        (&ranges::SLIDER, &SLIDER),
        (&ranges::DIAL, &DIAL),
        (&ranges::RANGE, &SLIDER),
        (&ranges::SPIN, &SPIN),
        (&ranges::DOUBLE, &SPIN),
        (&combo::COMBO, &COMBO),
        (&scroll::BAR, &SCROLL_BAR),
        (&scroll::INDICATOR, &INDICATOR),
        (&navigation::TAB_BAR, &TABS),
        (&navigation::SWIPE, &TABS),
        (&navigation::STACK, &STACK),
        (&popup::POPUP, &POPUP),
        (&popup::DIALOG, &DIALOG),
        (&popup::BOX, &BUTTON_BOX),
        (&popup::TIP, &TIP),
        (&popup::MENU, &MENU),
        (&popup::MENU_ITEM, &MENU_ITEM),
        (&popup::SEPARATOR, &SEPARATOR),
        (&popup::BAR, &MENU_BAR),
        (&popup::BAR_ITEM, &MENU_BAR_ITEM),
        (&navigation::SPLIT, &PANE),
        (&pages::PAGE_INDICATOR, &INDICATOR),
    ];
    for (class, nature) in classes {
        set_nature(e, class, nature);
    }
    for (name, nature) in [
        ("Label", &LABEL),
        ("TextField", &HINTED),
        ("TextArea", &HINTED),
        ("BusyIndicator", &INDICATOR),
        ("ToolSeparator", &SEPARATOR),
    ] {
        set_nature_of(e, &format!("qrc:/controls/{name}.qml"), nature);
    }
}

#[test]
fn mnemonics_go() {
    for (text, said) in [("&Save && go", "Save & go"), ("plain", "plain"), ("end&", "end"), ("ü&ö", "üö")] {
        assert_eq!(without_mnemonic(text), said);
    }
}
