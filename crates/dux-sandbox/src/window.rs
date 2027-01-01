//! A worker's windows, as the host tells the user interface of them and the other way around.

use std::sync::Arc;

/// One thing of a worker that lasts for a while: a surface, a window, a popup. No two have the same, also not one after
/// another was gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key(pub u64);

/// In logical pixels of the surface, y down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// What a worker did with its windows. Each comes after the one that made its key known.
#[derive(Debug)]
pub enum WindowEvent {
    /// A window to show by its title, or, `floating`, one of the worker's own among the user's.
    Toplevel {
        window: Key,
        surface: Key,
        floating: bool,
    },
    Title {
        window: Key,
        title: String,
    },
    /// Zero on an axis without a bound.
    SizeBounds {
        window: Key,
        minimum: (i32, i32),
        maximum: (i32, i32),
    },
    /// A window of the worker's own on a screen.
    Layer {
        window: Key,
        surface: Key,
        layer: Layer,
    },
    LayerChanged {
        window: Key,
        layer: Layer,
    },
    /// On a window or another popup's window, which is gone or dismissed if it isn't known.
    Popup {
        window: Key,
        surface: Key,
        parent: Key,
        placement: Placement,
    },
    /// The worker asks for another place for it.
    PopupMoved {
        window: Key,
        placement: Placement,
    },
    /// It wants the keyboard while it is open, for a press it was given just now. Comes before it is mapped.
    PopupGrab {
        window: Key,
    },
    /// It has contents from now on, or none any more.
    Mapped {
        window: Key,
        mapped: bool,
    },
    /// Last for this key.
    Gone {
        window: Key,
    },
    /// What the surface shows from now on. Of several that weren't taken yet only the newest comes, with the damage of all.
    Content {
        surface: Key,
        content: Content,
    },
}

/// What one commit of a surface left it with, all of one moment.
#[derive(Clone, Debug)]
pub struct Content {
    /// Goes up with each commit of a surface.
    pub commit: u64,
    /// `None` without a buffer.
    pub frame: Option<Frame>,
    /// Of the surface, in its logical pixels.
    pub size: (i32, i32),
    /// The part of the buffer that is shown, in the buffer's pixels: x, y, width, height.
    pub source: [f64; 4],
    /// `wl_output.transform` of the buffer.
    pub transform: u32,
    /// `None` if all of it takes input.
    pub input: Option<Arc<[Area]>>,
    /// The worker wants to know when it was shown, with [`Order::Presented`](crate::host::Order::Presented).
    pub wants_presented: bool,
}

/// A picture of a worker.
#[derive(Clone, Debug)]
pub struct Frame {
    /// The same for the same contents. A new commit without a new picture keeps it.
    pub serial: u64,
    pub size: (u32, u32),
    /// The DRM format, of the four with 8 bits in red, green, blue and alpha or padding. Alpha is premultiplied.
    pub format: u32,
    pub memory: Memory,
}

#[derive(Clone, Debug)]
pub enum Memory {
    /// The shell's own copy, in rows without a gap.
    Pixels {
        bytes: Arc<Vec<u8>>,
        /// What changed since the frame taken before. `None` for all of it.
        damage: Option<Arc<[Area]>>,
    },
    /// Memory of the GPU. Nothing writes to it any more when this is told.
    Gpu(Arc<GpuFrame>),
}

/// One use of a buffer in the GPU's memory. When the last of it is dropped, on any thread, the worker gets the buffer
/// back. So it has to be held until the GPU has read it.
#[derive(Debug)]
pub struct GpuFrame {
    /// The same one each time the worker shows the same buffer.
    pub buffer: Arc<GpuBuffer>,
    /// Returns the buffer when it is dropped.
    pub lease: Lease,
}

/// Calls back when it is dropped.
pub struct Lease(Option<Box<dyn FnOnce() + Send + Sync>>);

impl Lease {
    pub fn new(ended: impl FnOnce() + Send + Sync + 'static) -> Self {
        Self(Some(Box::new(ended)))
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(ended) = self.0.take() {
            ended();
        }
    }
}

impl std::fmt::Debug for Lease {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Lease")
    }
}

/// A buffer of the GPU's memory that the host has checked: planes within their files, a format and modifier that the
/// shell said it can sample.
#[derive(Debug)]
pub struct GpuBuffer {
    pub size: (u32, u32),
    pub format: u32,
    pub modifier: u64,
    pub planes: Vec<Plane>,
}

#[derive(Debug)]
pub struct Plane {
    #[cfg(unix)]
    pub file: std::os::fd::OwnedFd,
    pub offset: u32,
    pub stride: u32,
}

/// A worker's window in a layer, in the numbers of wlr-layer-shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layer {
    /// The name of a screen of the shell. `None` for it to pick one.
    pub screen: Option<String>,
    pub namespace: String,
    /// Zero on an axis that is held between two edges.
    pub size: (i32, i32),
    pub anchor: u32,
    pub exclusive_zone: i32,
    /// Top, right, bottom, left.
    pub margins: [i32; 4],
    pub keyboard: u32,
    pub layer: u32,
}

/// Where a popup asks to be, in its parent's coordinates and the numbers of `xdg_positioner`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Placement {
    pub size: (i32, i32),
    pub anchor_rect: Area,
    pub anchor: u32,
    pub gravity: u32,
    pub adjustment: u32,
    pub offset: (i32, i32),
}

/// What the user interface does with a worker's window. One for a key that is gone does nothing.
#[derive(Debug)]
pub enum WindowOrder {
    /// The size a window is to have, or `None` to leave it to the worker.
    Resize {
        window: Key,
        size: Option<(i32, i32)>,
    },
    Activated {
        window: Key,
        activated: bool,
    },
    /// The size the shell's own window for a layer has.
    LayerSize {
        window: Key,
        size: (i32, i32),
    },
    /// The shell won't show it, or no more. The worker is told once.
    Close {
        window: Key,
    },
    /// How many pixels a logical one has where the surface is shown.
    Scale {
        surface: Key,
        scale: f64,
    },
    /// On which screen it is, by name, for a worker that sees them.
    Entered {
        surface: Key,
        screen: Option<String>,
    },
    Input {
        surface: Key,
        input: Input,
    },
}

/// Input for one surface. Points are in its logical pixels. The surface the last `PointerEnter` was for has the pointer,
/// and so with the keyboard.
#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    PointerEnter(f64, f64),
    PointerMove(f64, f64),
    PointerLeave,
    /// A button by its number in Linux's `input-event-codes.h`.
    Button {
        button: u32,
        pressed: bool,
    },
    Wheel(Wheel),
    KeyboardEnter,
    KeyboardLeave,
    /// A key by its evdev code. No repeats.
    Key {
        key: u32,
        pressed: bool,
        /// The user pastes with it, and this is the text on the clipboard.
        pastes: Option<Arc<str>>,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wheel {
    /// 120 for a notch, as Qt has it: up and left are positive.
    pub angle: (f64, f64),
    /// From a device that has them.
    pub pixels: Option<(f64, f64)>,
    /// The fingers left the touchpad.
    pub ended: bool,
}

/// The user's keyboard, for all workers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keyboard {
    /// The compositor's keymap in xkb's text format, without the NUL. `None` without one.
    pub keymap: Option<Arc<[u8]>>,
    pub held: HeldModifiers,
    /// Keys a second, 0 for none, and milliseconds before the first.
    pub repeat: (i32, i32),
}

/// The masks as the compositor sends them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HeldModifiers {
    pub depressed: u32,
    pub latched: u32,
    pub locked: u32,
    pub group: u32,
}

/// A screen, for workers that may have windows on them.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub name: String,
    pub position: (i32, i32),
    /// In logical pixels.
    pub size: (i32, i32),
    pub scale: f64,
    /// In thousandths of a hertz.
    pub refresh: i32,
}

/// What the shell's renderer can take from a worker's GPU.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gpu {
    /// Of the render node.
    pub device: u64,
    /// Formats with their modifiers.
    pub formats: Vec<(u32, u64)>,
}
