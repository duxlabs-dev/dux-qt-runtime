//! Input as a window gets it. Key codes and buttons are Qt's numbers, which QML code compares against.

use crate::Point;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers(pub u32);

impl Modifiers {
    pub const NONE: Self = Self(0);
    pub const SHIFT: Self = Self(0x0200_0000);
    /// Command on macOS, as Qt swaps it with Control there.
    pub const CONTROL: Self = Self(0x0400_0000);
    pub const ALT: Self = Self(0x0800_0000);
    /// Control on macOS.
    pub const META: Self = Self(0x1000_0000);
    pub const KEYPAD: Self = Self(0x2000_0000);

    pub fn contains(self, o: Self) -> bool {
        self.0 & o.0 == o.0
    }

    pub fn with(self, o: Self) -> Self {
        Self(self.0 | o.0)
    }
}

/// `Qt.LeftButton` and the others: one bit each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Button(pub u32);

impl Button {
    pub const NONE: Self = Self(0);
    pub const LEFT: Self = Self(1);
    pub const RIGHT: Self = Self(2);
    pub const MIDDLE: Self = Self(4);
    pub const BACK: Self = Self(8);
    pub const FORWARD: Self = Self(16);
    pub const ALL: Self = Self(0x07ff_ffff);
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScrollPhase {
    #[default]
    None,
    Begin,
    Update,
    End,
    Momentum,
}

#[derive(Clone, Debug, PartialEq)]
pub enum InputEvent {
    PointerMove {
        pos: Point,
        modifiers: Modifiers,
        time_ms: u64,
    },
    PointerPress {
        pos: Point,
        button: Button,
        modifiers: Modifiers,
        time_ms: u64,
    },
    PointerRelease {
        pos: Point,
        button: Button,
        modifiers: Modifiers,
        time_ms: u64,
    },
    PointerLeave,
    /// The system took the mouse with its buttons held. They are up without a release.
    PointerCancel,
    /// `angle` in eighths of a degree, 120 to a notch. `pixels` for devices that scroll by distance.
    Wheel {
        pos: Point,
        angle: Point,
        pixels: Option<Point>,
        inverted: bool,
        phase: ScrollPhase,
        modifiers: Modifiers,
        time_ms: u64,
    },
    Touch {
        id: u64,
        phase: TouchPhase,
        pos: Point,
        pressure: f32,
        time_ms: u64,
    },
    /// The touches since the last one happened together, and take effect now.
    TouchFrame,
    Pinch {
        phase: TouchPhase,
        pos: Point,
        scale: f64,
        rotation: f64,
        time_ms: u64,
    },
    Key(KeyEvent),
    Ime(ImeEvent),
    Drop(DropEvent),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchPhase {
    Begin,
    Update,
    End,
    Cancel,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KeyEvent {
    pub pressed: bool,
    /// `Qt.Key_*`.
    pub key: u32,
    pub text: String,
    pub modifiers: Modifiers,
    pub repeat: bool,
    pub scan_code: u32,
    /// `Qt.Key_*` of the key without Shift, which shortcuts such as Ctrl+Shift+1 mean. 0 if it isn't known.
    pub plain: u32,
    pub time_ms: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ImeEvent {
    /// Composition text, with the caret as a byte offset in it.
    Preedit {
        text: String,
        caret: Option<usize>,
    },
    Commit(String),
    /// A commit carrying a cursor attribute for the empty preedit.
    CommitWithCursor(String),
    /// Bytes to delete before and after the caret, ahead of a commit.
    Delete {
        before: usize,
        after: usize,
    },
    /// Another text in place of bytes of [`crate::ImeState::text`], such as é for the e that was held down. The caret
    /// stays at its letter.
    Replace {
        range: std::ops::Range<usize>,
        text: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum DropEvent {
    Enter { pos: Point, formats: Vec<String>, actions: u32 },
    Move { pos: Point, actions: u32 },
    Leave,
    Drop { pos: Point, data: Vec<(String, Vec<u8>)>, action: u32 },
}

/// `Qt.CursorShape`, by number, so that a value from QML passes straight through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CursorShape(pub u32);
