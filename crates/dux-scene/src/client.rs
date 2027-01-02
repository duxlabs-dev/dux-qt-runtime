//! Pictures that another process drew, and the keyboard as it would have it from the compositor: what it takes to show
//! the windows of programs inside of ours.

use std::rc::Rc;
use std::sync::Arc;

use crate::Rect;

/// Draws what other processes drew, without a copy where it is in the GPU's memory.
pub trait ClientBuffers {
    /// What the GPU of this renderer can read. `None` where only [`ClientMemory::Pixels`] can be drawn.
    fn gpu(&self) -> Option<ClientGpu>;
    /// A place for one surface's pictures. `told` is called from the loop, never from inside a call of this.
    fn surface(&self, told: Rc<dyn Fn(ClientTold)>) -> Rc<dyn ClientSurface>;
}

/// Dropping it takes its texture away, and gives the picture back once the GPU is done with it.
pub trait ClientSurface {
    /// For [`crate::TextureSource::External`], the same for as long as this is there. Nothing is drawn without a picture.
    fn texture(&self) -> u64;
    /// Replaces the picture, and repaints the windows that show it. `None` for nothing.
    fn show(&self, frame: Option<ClientFrame>);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientTold {
    /// A frame that leaves something of this commit's picture to see was given to a screen. Of several pictures between two
    /// frames only the last is told, and one that is covered only once it isn't any more.
    Presented(u64),
    /// It can't be drawn. The one before stays.
    Refused(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClientGpu {
    /// The path of the render node, and its device number.
    pub node: std::path::PathBuf,
    pub device: u64,
    /// The DRM formats it can sample, each with a modifier. Of the four with 8 bits in red, green, blue and alpha or
    /// padding, and never `DRM_FORMAT_MOD_INVALID`.
    pub formats: Vec<(u32, u64)>,
}

pub struct ClientFrame {
    /// Goes up with each. Comes back in [`ClientTold::Presented`].
    pub commit: u64,
    /// The same as that of the frame before if the picture is the same: there is nothing to read then, only a frame to
    /// draw so that `commit` can be told.
    pub serial: u64,
    pub size: (u32, u32),
    /// A DRM format. Alpha is premultiplied, in sRGB.
    pub format: u32,
    pub memory: ClientMemory,
}

pub enum ClientMemory {
    Pixels {
        /// In rows without a gap. With a format that has no alpha the byte in its place is 255 already, and is drawn
        /// as it is. Held until another picture, or none, is shown.
        bytes: Arc<dyn AsRef<[u8]> + Send + Sync>,
        /// What changed since the picture shown before, in pixels. `None` for all of it.
        damage: Option<Arc<[Rect]>>,
    },
    #[cfg(target_os = "linux")]
    Gpu {
        /// The same one each time the same buffer is shown, to import it only once.
        buffer: Arc<dyn ClientDmabuf>,
        /// Dropped, on any thread, when the GPU is done with the picture and its owner can draw the next into it.
        lease: Box<dyn Send>,
    },
}

/// Memory of the GPU that is drawn to, and whose planes and sizes were checked.
#[cfg(target_os = "linux")]
pub trait ClientDmabuf: Send + Sync {
    fn modifier(&self) -> u64;
    /// The file of each plane, its offset and the bytes from one row to the next.
    fn planes(&self) -> Vec<(std::os::fd::BorrowedFd<'_>, u32, u32)>;
}

/// The user's keyboard as the compositor told of it. While a key is handled it is as it was for that key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyboardState {
    /// In xkb's text format, without the NUL.
    pub keymap: Arc<[u8]>,
    /// The masks: depressed, latched, locked, and the layout.
    pub modifiers: [u32; 4],
    /// Keys a second, 0 for none, and milliseconds before the first.
    pub repeat: (i32, i32),
}
