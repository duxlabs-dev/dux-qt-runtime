//! What one worker may make the shell hold. A worker over one is disconnected.

pub const SURFACES: usize = 64;
pub const REGIONS: usize = 256;
/// A round shape has about one for each row at its top and bottom: this is enough for one as large as a 4K screen.
pub const REGION_RECTS: usize = 2048;
pub const FRAME_CALLBACKS: usize = 32;
pub const BUFFER_AXIS: i32 = 8192;
/// As many as an 8K screen has.
pub const BUFFER_PIXELS: i64 = 32 << 20;
/// Copies of surface contents the shell holds for one worker. Two of an 8K screen, as one is shown while the next is
/// drawn, and as much again for its other windows.
pub const SESSION_BYTES: i64 = 384 << 20;
pub const TITLE: usize = 256;
/// Popups open on one window at a time.
pub const POPUPS: usize = 8;
/// A popup is a menu or a hint next to what it is for, not a screen of its own.
pub const POPUP_AXIS: i32 = 1024;
pub const POPUP_OFFSET: i32 = 512;
/// Files of buffers the shell holds open for one worker: one for each pool of memory, and at most two for each plane of
/// a buffer on the GPU.
pub const BUFFER_FILES: usize = SURFACES * 3;
/// A worker with this few isn't the one to disconnect when the shell runs out of them.
pub const FEW_BUFFER_FILES: usize = 32;
/// Windows of its own a worker has on the screens at a time, if it may have any.
pub const LAYER_SURFACES: usize = 8;
pub const NAMESPACE: usize = 64;
/// Protocol objects of any kind. Each costs the shell memory, and most kinds have no other limit.
pub const OBJECTS: usize = 4096;
/// The numbers those may have. Some that are free wait for the worker to hear of it.
pub const NUMBERS: usize = 4 * OBJECTS;
/// Far above any refresh rate: a worker past it isn't waiting for its frames to be shown.
pub const COMMITS_PER_SECOND: u32 = 1000;
/// The same for each of many windows that are shown at once.
pub const COMMITS_PER_SHOWN: u32 = 300;
/// More of them than this may be shown, but have to share.
pub const SHOWN: usize = 16;
/// What a popup or a window of the worker's own counts for among those: the shell opens a window of its own for each.
pub const COMMITS_PER_WINDOW: u32 = 25;
/// What counts as one of those too, of contents the shell copies when it has shown nothing since the last it copied, or
/// never copied any.
/// Two windows as large as an 8K screen can open at once.
pub const COPIED_BYTES_PER_COMMIT: i64 = 512 << 10;
/// The same for rows, as each can be a read of its own however short it is.
pub const COPIED_ROWS_PER_COMMIT: i32 = 256;
