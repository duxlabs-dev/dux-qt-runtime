//! Windows and the desktop around them. A backend implements [`Platform`] and [`Window`]; the runtime implements
//! [`App`] and [`WindowHandler`].
//!
//! Everything runs on the main thread. Other threads reach it only through a [`Waker`]. The backend never calls into
//! the runtime from inside a call the runtime made: it queues the event and delivers it from its loop.

use std::any::Any;
use std::cell::RefCell;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::{CursorShape, Frame, InputEvent, Insets, Modifiers, Pixels, Point, Rect, Size, TextEngine};

/// Wakes the main loop from any thread: [`App::wake`] runs soon after. Wakes coalesce.
pub type Waker = Arc<dyn Fn() + Send + Sync>;

pub trait App {
    /// Once, before anything else. Windows can be asked for from then on, and may appear only after it returns.
    fn start(&mut self);
    /// Takes what other programs asked for so far, which the next [`App::wake`] does. If there is any, the platform tells
    /// the input that came before it first.
    fn collect(&mut self) -> bool {
        false
    }
    /// After a wake, after `deadline` passed, and after each batch of events.
    fn wake(&mut self);
    /// Whether the last wake left nothing for the next. What it opened may still clear its field, so letters held back
    /// for that come after.
    fn settled(&self) -> bool {
        true
    }
    /// When [`App::wake`] should run next with nothing else happening.
    fn deadline(&self) -> Option<Instant>;
    /// Work that can wait until after the platform delivers due frames.
    fn has_incubators(&self) -> bool {
        false
    }
    /// Advance asynchronous creation only while there is spare time.
    fn incubate_until(&mut self, _deadline: Instant) {}
    /// Until then, does what may save time later. Only called while windows are up and nothing moves. Says whether
    /// anything is left to do.
    fn idle(&mut self, _until: Instant) -> bool {
        false
    }
    fn event(&mut self, event: AppEvent);
}

#[derive(Clone, Debug, PartialEq)]
pub enum AppEvent {
    ScreensChanged,
    ApplicationStateChanged(ApplicationState),
    ColorSchemeChanged,
    /// Something of [`Platform::style_hints`] is different.
    HintsChanged,
    ClipboardChanged,
    /// Something of [`Platform::keyboard`] is different.
    KeyboardChanged,
    /// The user reopened the app: a click on its Dock icon.
    Reopen,
    OpenUrls(Vec<String>),
    /// The system asks the app to quit.
    QuitRequested,
    Tray {
        id: u64,
        event: TrayEvent,
    },
    Menu {
        id: u64,
        item: Option<u64>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplicationState {
    Suspended = 0,
    Hidden = 1,
    Inactive = 2,
    Active = 4,
}

/// Platform overrides for desktop interaction defaults, in logical pixels and milliseconds.
#[derive(Clone, Copy, Debug, Default)]
pub struct StyleHints {
    pub cursor_flash_ms: Option<u32>,
    pub press_and_hold_ms: Option<u32>,
    pub drag_distance: Option<u32>,
    pub keyboard_repeat_hz: Option<f64>,
    pub keyboard_input_ms: Option<u32>,
    pub password_character: Option<char>,
    pub menu_shortcuts: Option<bool>,
    pub hover_effects: Option<bool>,
    /// Whether Tab stops at every control, or only where text goes and at lists, as macOS has it unless told otherwise.
    pub tab_to_all: Option<bool>,
    /// Whether the user asks for less motion, and for more contrast.
    pub less_motion: Option<bool>,
    pub more_contrast: Option<bool>,
    pub menu_wraps: Option<bool>,
}

/// Graphics API of the renderer shared by the platform's windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GraphicsApi {
    #[default]
    Unknown,
    Software,
    OpenGl,
    Vulkan,
    Metal,
    Null,
    Direct3D12,
}

pub trait Platform {
    fn graphics_api(&self) -> GraphicsApi {
        GraphicsApi::Unknown
    }
    fn style_hints(&self) -> StyleHints {
        StyleHints::default()
    }
    /// What text has that asks for nothing else.
    fn application_font(&self) -> crate::FontSpec {
        // As Qt has it without a desktop's settings: 9 points.
        crate::FontSpec {
            families: ["Sans Serif".into()].into_iter().collect(),
            pixel_size: 12.0,
            ..Default::default()
        }
    }
    /// Pixels an inch for sizes in points: 96, and 72 on macOS.
    fn logical_dpi(&self) -> f64 {
        96.0
    }
    fn application_state(&self) -> ApplicationState {
        ApplicationState::Inactive
    }
    fn plugin_name(&self) -> &'static str {
        "offscreen"
    }
    fn supports_multiple_windows(&self) -> bool {
        false
    }
    fn run(self: Rc<Self>, app: Box<dyn App>) -> i32;
    /// Lets go of what drawing left behind and nothing on show needs. For when nothing is likely to move for a while.
    fn rest(&self) {}
    /// As if the graphics driver was reset, to test what follows.
    #[doc(hidden)]
    fn lose_gpu(&self) {}
    /// Ends [`Platform::run`] with `code` once the current event is done.
    fn exit(&self, code: i32);
    fn waker(&self) -> Waker;
    /// Where the loop can wait for descriptors itself, which saves a thread and the wakeups between the two.
    #[cfg(unix)]
    fn watched(&self) -> Option<&crate::Watched> {
        None
    }
    fn text(&self) -> Rc<dyn TextEngine>;
    fn screens(&self) -> Vec<Screen>;
    /// The scale that a window on this screen will have, or on the first one. [`Screen::scale`] can be a rounded one.
    fn window_scale(&self, screen: Option<u64>) -> f64 {
        let all = self.screens();
        all.iter().find(|s| Some(s.id) == screen).or(all.first()).map_or(1.0, |s| s.scale)
    }
    fn open(&self, spec: WindowSpec, handler: Rc<dyn WindowHandler>) -> Result<Rc<dyn Window>, String>;
    /// The keys held now, where the system tells of them apart from an event.
    fn modifiers(&self) -> Modifiers {
        Modifiers::NONE
    }
    fn clipboard(&self, kind: ClipboardKind) -> Rc<dyn Clipboard>;
    fn dark_mode(&self) -> Option<bool>;
    fn double_click_ms(&self) -> u32;
    fn open_url(&self, url: &str) -> bool;
    fn beep(&self);
    fn set_app_id(&self, id: &str);
    /// Asks for a token with which another application may take the focus, on account of the last input here. `done`
    /// is always called, with none if the platform has no such thing or refuses.
    fn activation_token(&self, done: Box<dyn FnOnce(Option<String>)>) {
        done(None)
    }
    /// The system's own icons by freedesktop name, which come before a theme's files unless the user chose the theme.
    fn theme_icons(&self) -> Option<Arc<dyn ThemeIcons>> {
        None
    }
    /// What gets shaders ready ahead of the frame that draws them first.
    fn shaders(&self) -> Option<Arc<dyn ShaderMaker>> {
        None
    }
    fn file_dialog(&self, spec: FileDialog, done: Box<dyn FnOnce(Option<Vec<PathBuf>>)>);
    /// Shows, changes or removes a tray icon. A choice from its menu arrives as [`AppEvent::Menu`] with `id`.
    fn tray(&self, id: u64, icon: Option<TrayIcon>);
    /// Shows a native menu. The choice arrives as [`AppEvent::Menu`] with `id`, or with no item when dismissed.
    fn popup_menu(&self, id: u64, menu: Vec<MenuItem>, at: MenuPlace);
    /// Renders without a window, for `Item.grabToImage` and tests.
    fn render(&self, frame: &Frame, scale: f64) -> Result<Pixels, String>;
    fn snapshot(&self, frame: &Frame, scale: f64) -> Result<Arc<dyn crate::Snapshot>, String> {
        Ok(Arc::new(self.render(frame, scale)?))
    }
    /// Renderer name and versions, for `GraphicsInfo` and bug reports.
    fn graphics_info(&self) -> String;
    /// A place for the pictures of a video. `None` where they can only come as [`Pixels`].
    fn video_surface(&self) -> Option<Rc<dyn VideoSurface>> {
        None
    }
    /// Draws what other processes drew. `None` where it can't.
    fn client_buffers(&self) -> Option<Rc<dyn crate::ClientBuffers>> {
        None
    }
    /// `None` without a keyboard, or where the platform doesn't tell.
    fn keyboard(&self) -> Option<crate::KeyboardState> {
        None
    }
    /// Stands for the last press of a key or a button that the system gave this program. Never the same for two.
    fn last_press(&self) -> Option<u64> {
        None
    }
    /// What only a desktop's shell needs. `None` where there is no compositor to ask.
    fn desktop(&self) -> Option<Rc<dyn crate::Desktop>> {
        None
    }
    /// The backend's own type, for the platform modules (layer shell, screen capture) that need more than this.
    fn as_any(&self) -> &dyn Any;
}

/// Draws the pictures of a video from the memory they were decoded to. Dropping it takes its texture away.
pub trait VideoSurface {
    /// For [`crate::TextureSource::External`], once [`VideoSurface::show`] took a picture.
    fn texture(&self) -> u64;
    /// Replaces the picture, and repaints the windows that show it. It must not be written to again for as long as
    /// anything holds on to it. False if this one can't be drawn, which leaves the last: pass [`Pixels`] then.
    ///
    /// On macOS it is an `objc2_core_foundation::CFRetained<objc2_core_video::CVPixelBuffer>`, with an IOSurface
    /// that Metal can use. In NV12 (`420v` or `420f`), which takes the least memory, or in BGRA, and not in HDR.
    ///
    /// On Linux it is a [`Dmabuf`], or what [`VideoMemory::fill`] gave.
    fn show(&self, picture: Box<dyn Any>) -> bool;
    /// Nothing shows the picture any more, until the next comes.
    fn clear(&self) {}
    /// The modifiers of a [`Dmabuf`] in NV12 that can be drawn, for the decoder to choose from. Waits for the GPU to be ready.
    /// Empty where pictures can only come as [`Pixels`].
    #[cfg(target_os = "linux")]
    fn layouts(&self) -> Vec<u64> {
        Vec::new()
    }
    /// As [`VideoSurface::layouts`], for P010.
    #[cfg(target_os = "linux")]
    fn ten_bit_layouts(&self) -> Vec<u64> {
        Vec::new()
    }
    /// Takes the pictures of a decoder that has no GPU. `None` where they can only come as [`Pixels`]. Ask for it again
    /// when `show` refuses one: the GPU may be another.
    fn memory(&self) -> Option<Arc<dyn VideoMemory>> {
        None
    }
}

/// Copies pictures to where the GPU reads them. Works on any thread: best on the decoder's.
pub trait VideoMemory: Send + Sync {
    /// What [`VideoSurface::show`] takes, of the surface that this is of. `picture` isn't needed after it. `None` for
    /// one that can't be drawn: pass [`Pixels`] then.
    fn fill(&self, picture: &Planar) -> Option<Box<dyn Any + Send>>;
}

/// A picture in ordinary memory, in brightness and colour at half its size.
#[derive(Clone, Copy, Debug)]
pub struct Planar<'a> {
    pub size: (u32, u32),
    pub format: PlanarFormat,
    /// The last is empty where there are only two.
    pub planes: [PlanarPlane<'a>; 3],
    pub matrix: YuvMatrix,
    /// Black is 0 and white 255, not 16 and 235.
    pub full_range: bool,
    /// `None` for all that isn't HDR.
    pub hdr: Option<Hdr>,
}

/// From its first row on. The last one may end with the picture.
#[derive(Clone, Copy, Debug, Default)]
pub struct PlanarPlane<'a> {
    pub bytes: &'a [u8],
    /// Bytes from one row to the next.
    pub stride: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanarFormat {
    /// Y, U and V.
    I420,
    /// Y, and U and V in turns.
    Nv12,
    /// As I420 with 10 bits in the lower ones of two bytes, the first byte the lower.
    I010,
    /// As NV12 with 10 bits in the upper ones of two bytes, the first byte the lower.
    P010,
}

/// A picture in NV12 or P010 in memory of the GPU, as Linux hands it from one library to another.
#[cfg(target_os = "linux")]
pub struct Dmabuf {
    pub size: (u32, u32),
    /// It is in P010, with a layout of [`VideoSurface::ten_bit_layouts`].
    pub ten_bits: bool,
    /// How the memory is laid out. It must be known, so never `DRM_FORMAT_MOD_INVALID`.
    pub modifier: u64,
    /// Brightness and colour.
    pub planes: [DmabufPlane; 2],
    pub matrix: YuvMatrix,
    /// Black is 0 and white 255, not 16 and 235.
    pub full_range: bool,
    /// `None` for all that isn't HDR.
    pub hdr: Option<Hdr>,
    /// The number of the device file whose GPU has the memory, if known. Another GPU's can't be drawn.
    pub device: Option<u64>,
    /// Dropped, on any thread, when the picture was read and its memory can have the next.
    pub lease: Box<dyn Send>,
}

#[cfg(target_os = "linux")]
pub struct DmabufPlane {
    pub file: std::os::fd::OwnedFd,
    pub offset: u32,
    /// Bytes from one row to the next.
    pub stride: u32,
}

/// How the light of a video in HDR is written down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hdr {
    pub curve: HdrCurve,
    pub primaries: Primaries,
    /// The brightest there is in it, in candela per square metre, if its file says.
    pub peak: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HdrCurve {
    /// SMPTE ST 2084: a number stands for so much light, up to 10,000 cd/m².
    Pq,
    /// ARIB STD-B67: a number stands for a part of the most that the screen can do.
    Hlg,
}

/// What red, green and blue are. White is D65 in each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Primaries {
    Bt709,
    /// Of Display P3.
    P3,
    #[default]
    Bt2020,
}

/// What brightness and colour of a video were made with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum YuvMatrix {
    /// Of small pictures.
    Bt601,
    #[default]
    Bt709,
    Bt2020,
}

/// Works on any thread.
pub trait ThemeIcons: Send + Sync {
    fn has(&self, name: &str) -> bool;
    /// In the colour of the system's text.
    fn draw(&self, name: &str, width: u32, height: u32) -> Option<Pixels>;
}

/// Works on any thread.
pub trait ShaderMaker: Send + Sync {
    /// Compiles it for the GPU. A frame that needs it meanwhile waits for that.
    fn make(&self, program: &crate::ShaderProgram);
}

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    /// Stable while the screen is connected.
    pub id: u64,
    pub name: String,
    pub manufacturer: String,
    pub model: String,
    pub serial: String,
    pub geometry: Rect,
    /// Without the menu bar, docks and panels.
    pub available: Rect,
    pub scale: f64,
    pub physical_mm: Size,
    pub refresh_hz: f64,
    pub orientation: u32,
}

#[derive(Clone, Debug)]
pub struct WindowSpec {
    pub role: WindowRole,
    pub title: String,
    pub app_id: String,
    /// Zero for one the platform picks.
    pub size: Size,
    pub min: Size,
    /// Infinite where unbounded.
    pub max: Size,
    pub screen: Option<u64>,
    /// `Qt.WindowFlags` as QML set them.
    pub flags: u32,
    pub transparent: bool,
    pub decorations: bool,
    /// Whether the platform may draw the frame itself where the desktop draws none.
    pub own_frame: bool,
    pub state: WindowState,
}

impl WindowSpec {
    pub fn new(role: WindowRole, size: Size) -> Self {
        Self {
            role,
            title: String::new(),
            app_id: String::new(),
            size,
            min: Size::default(),
            max: Size::new(f64::INFINITY, f64::INFINITY),
            screen: None,
            flags: 0,
            transparent: false,
            decorations: true,
            own_frame: true,
            state: WindowState::Normal,
        }
    }
}

#[derive(Clone, Debug)]
pub enum WindowRole {
    Toplevel {
        parent: Option<Rc<dyn Window>>,
    },
    Popup {
        parent: Rc<dyn Window>,
        anchor: PopupAnchor,
        /// Takes the keyboard while its parent stays active. A press outside is swallowed and asks it to close.
        grab: bool,
        /// What [`Platform::last_press`] was when the user asked for it. Without it, or if it isn't the last any more, there is
        /// no grab. `None` for the last there is.
        press: Option<u64>,
    },
    /// A panel at a screen's edge: `wlr-layer-shell` on Wayland, a window kept at the edge on Windows. macOS has none.
    Layer(LayerSpec),
    Lock {
        screen: u64,
    },
}

/// As `xdg_positioner`: edges and gravity are `Qt.Edges` bits, adjustment is quickshell's `PopupAdjustment` bits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PopupAnchor {
    pub rect: Rect,
    pub edges: u32,
    pub gravity: u32,
    pub adjustment: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayerSpec {
    /// 0 background, 1 bottom, 2 top, 3 overlay.
    pub layer: u32,
    pub namespace: String,
    pub anchors: u32,
    pub margins: Insets,
    pub exclusive_zone: i32,
    /// 0 none, 1 exclusive, 2 on demand.
    pub keyboard: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WindowState {
    #[default]
    Normal,
    Minimized,
    Maximized,
    Fullscreen,
}

pub trait Window: std::fmt::Debug {
    fn id(&self) -> u64;
    fn show(&self);
    fn hide(&self);
    fn close(&self);
    /// Asks for [`WindowHandler::frame`] at the next refresh. Repeated calls ask once.
    fn request_frame(&self);
    fn scale(&self) -> f64;
    fn size(&self) -> Size;
    fn set_size(&self, size: Size);
    fn set_limits(&self, min: Size, max: Size);
    /// On the desktop, where the system tells it.
    fn position(&self) -> Option<Point>;
    /// Moves the window, where the system allows it: Wayland does not. It answers with [`WindowEvent::Moved`].
    fn set_position(&self, _: Point) {}
    /// The screen it is on from the next time it shows, where the system lets a program choose.
    fn set_screen(&self, _: Option<u64>) {}
    fn set_title(&self, title: &str);
    fn set_state(&self, state: WindowState);
    fn set_cursor(&self, cursor: CursorShape);
    fn activate(&self);
    fn start_move(&self);
    /// `edges` in `Qt.Edges` bits.
    fn start_resize(&self, edges: u32);
    fn set_decorations(&self, on: bool);
    /// Where input is accepted. `None` for the whole window.
    fn set_input_region(&self, region: Option<Vec<Rect>>);
    fn set_opaque_region(&self, region: Option<Vec<Rect>>);
    /// Where what is behind the window shows blurred. `None` for nowhere.
    fn set_blur_region(&self, region: Option<Vec<Rect>>);
    fn set_layer(&self, spec: &LayerSpec);
    fn reposition_popup(&self, anchor: PopupAnchor, size: Size);
    /// For a popup that is hidden: the `grab` and the `press` of [`WindowRole::Popup`] with which it shows next.
    fn set_popup_grab(&self, grab: bool, press: Option<u64>);
    /// Turns text input on with the caret's box, or off.
    fn set_ime(&self, caret: Option<ImeState>);
    /// A change of what [`WindowHandler::accessibility`] gave.
    fn set_accessibility(&self, tree: Rc<AccessTree>);
    /// The drag takes the button's release: the window gets [`WindowEvent::DragFinished`] instead.
    fn start_drag(&self, drag: DragSpec);
    fn as_any(&self) -> &dyn Any;
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImeState {
    pub caret: Rect,
    pub hints: u32,
    pub text: String,
    /// Byte offsets of the caret and the selection's other end.
    pub cursor: usize,
    pub anchor: usize,
    /// Whether the last [`crate::ImeEvent::Preedit`] still shows. Without it the input method's composition is over.
    pub composing: bool,
}

pub trait WindowHandler {
    /// Whether a layer may supply its first frame while the platform still has to arrange
    /// a target for it. A handler that queues a swap notification must wait for the target.
    fn can_prepare_frame(&self) -> bool {
        false
    }
    /// `now` is when the frame is due on screen. Advances animations and gives the frame, or `None` with nothing new.
    fn frame(&self, now: Instant) -> Option<Frame>;
    /// Whether the event was used.
    fn input(&self, event: InputEvent) -> bool;
    fn event(&self, event: WindowEvent);
    /// The `Qt.DropAction` with which the window takes what is over it, or took what fell. 0 for none.
    fn drop_action(&self) -> u32 {
        0
    }
    /// For the first time something asks what is in the window. The tree is kept up from then on, and what changes
    /// arrives with [`Window::set_accessibility`]. Before that it costs nothing.
    fn accessibility(&self) -> Option<Rc<AccessTree>> {
        None
    }
    /// Stop following the tree until the next request.
    fn accessibility_stopped(&self) {}
}

#[derive(Clone, Debug, PartialEq)]
pub enum WindowEvent {
    Shown,
    Hidden,
    Resized(Size),
    Moved(Point),
    ScaleChanged(f64),
    ScreenChanged(Option<u64>),
    StateChanged(WindowState),
    ActiveChanged(bool),
    CloseRequested,
    Closed,
    /// `Drag.exec` ended with this `Qt.DropAction`.
    DragFinished(u32),
    AccessAction {
        node: u64,
        action: AccessAction,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardKind {
    Clipboard,
    /// The primary selection. Elsewhere than Linux it is a clipboard of the app's own.
    Selection,
}

pub trait Clipboard {
    fn text(&self) -> String {
        self.data("text/plain").map(|d| String::from_utf8_lossy(&d).into_owned()).unwrap_or_default()
    }

    fn set_text(&self, text: &str) {
        self.set(vec![("text/plain".into(), text.into())]);
    }

    fn formats(&self) -> Vec<String>;
    fn data(&self, mime: &str) -> Option<Vec<u8>>;
    fn set(&self, items: Vec<(String, Vec<u8>)>);

    /// It has changed, and the app's `ClipboardChanged` is still to come. Input can overtake that.
    fn is_news(&self) -> bool {
        false
    }

    /// Reads without waiting for the program that has it. `done` gets all there is of `mime`, or `None` if that is more than
    /// `most` bytes or not there `within` this time from now, however slowly it comes. On any thread, and maybe before this
    /// returns. Dropping what this returns calls it off, though `done` can be on its way by then.
    fn read(&self, mime: &str, most: usize, within: Duration, done: ClipboardRead) -> crate::Hold {
        _ = within;
        done(self.data(mime).filter(|data| data.len() <= most));
        Box::new(())
    }
}

pub type ClipboardRead = Box<dyn FnOnce(Option<Vec<u8>>) + Send>;

#[derive(Clone, Debug)]
pub struct DragSpec {
    pub data: Vec<(String, Vec<u8>)>,
    /// At the window's scale.
    pub image: Option<Rc<Pixels>>,
    pub hot_spot: Point,
    pub actions: u32,
}

#[derive(Clone, Debug, Default)]
pub struct FileDialog {
    pub title: String,
    pub kind: FileDialogKind,
    pub folder: Option<PathBuf>,
    pub name: String,
    /// `("Images", ["*.png", "*.jpg"])`.
    pub filters: Vec<(String, Vec<String>)>,
    /// Which of them is on at first.
    pub filter: usize,
    /// What the button says that takes the files, if not the system's word.
    pub accept: String,
    /// The window it belongs to. macOS attaches it there.
    pub parent: Option<Rc<dyn Window>>,
    pub link: FileDialogLink,
}

/// What passes between a dialog on the screen and who asked for it until it is answered.
#[derive(Clone, Default)]
pub struct FileDialogLink(Rc<LinkEnds>);

#[derive(Default)]
struct LinkEnds {
    filter: RefCell<Option<Rc<dyn Fn(usize)>>>,
    close: RefCell<Option<Box<dyn FnOnce()>>>,
}

impl FileDialogLink {
    pub fn on_filter(&self, f: impl Fn(usize) + 'static) {
        *self.0.filter.borrow_mut() = Some(Rc::new(f));
    }

    /// For the platform, when another filter was picked.
    pub fn filter_picked(&self, index: usize) {
        let f = self.0.filter.borrow().clone();
        if let Some(f) = f {
            f(index);
        }
    }

    /// For the platform: how to take the dialog off the screen.
    pub fn on_close(&self, f: impl FnOnce() + 'static) {
        *self.0.close.borrow_mut() = Some(Box::new(f));
    }

    /// Does nothing where the platform can't, or once the dialog is answered.
    pub fn close(&self) {
        let f = self.0.close.borrow_mut().take();
        if let Some(f) = f {
            f();
        }
    }

    /// For the platform, when the dialog is answered.
    pub fn closed(&self) {
        self.0.close.borrow_mut().take();
    }
}

impl std::fmt::Debug for FileDialogLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FileDialogLink")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FileDialogKind {
    #[default]
    Open,
    OpenMany,
    Save,
    Folder,
}

#[derive(Clone, Debug)]
pub struct TrayIcon {
    /// The application's, by which a tray may remember the icon.
    pub name: String,
    pub icon: Option<Rc<Pixels>>,
    /// macOS recolours it for the menu bar.
    pub template: bool,
    pub tooltip: String,
    pub menu: Vec<MenuItem>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayEvent {
    Activated,
    DoubleClicked,
    MiddleClicked,
    MenuRequested,
    /// Clicked on macOS, where that opens its menu.
    Opened,
    MenuShown,
    MenuHidden,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MenuItem {
    Separator,
    Action { id: u64, text: String, enabled: bool, checked: Option<bool>, shortcut: String, children: Vec<MenuItem> },
}

pub fn without_mnemonic(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text.chars();
    while let Some(c) = rest.next() {
        out.extend(if c == '&' { rest.next() } else { Some(c) });
    }
    out
}

#[derive(Clone, Debug)]
pub enum MenuPlace {
    Pointer,
    Window { window: Rc<dyn Window>, at: Point },
}

/// What assistive technology sees. Hidden items are left out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AccessTree {
    /// Qt.application.name, independent of the window title and desktop ID.
    pub application_name: String,
    /// Parents before children. The first is the window's root.
    pub nodes: Vec<AccessNode>,
    pub focus: Option<u64>,
    /// The last of `Accessible.announce`.
    pub announcement: Option<Announcement>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Announcement {
    /// Tells two of the same words apart.
    pub id: u64,
    pub message: String,
    /// Interrupts what is being said.
    pub assertive: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AccessNode {
    pub id: u64,
    pub parent: Option<u64>,
    /// `Accessible.Role` by number.
    pub role: u32,
    pub name: String,
    pub description: String,
    pub value: String,
    /// `Accessible.id`, for tests and scripts.
    pub identifier: String,
    /// In the window.
    pub rect: Rect,
    pub labelled_by: Option<u64>,
    pub enabled: bool,
    /// Outside of the window.
    pub offscreen: bool,
    pub focusable: bool,
    /// The focus is on it or in it.
    pub focused: bool,
    pub checkable: bool,
    pub checked: bool,
    /// Neither checked nor not.
    pub mixed: bool,
    pub selectable: bool,
    pub selected: bool,
    pub pressed: bool,
    pub expanded: Option<bool>,
    pub editable: bool,
    pub read_only: bool,
    pub multi_line: bool,
    pub password: bool,
    pub search: bool,
    pub selectable_text: bool,
    /// Where the selection in `value` began and where the caret is, in bytes. A caret alone has both the same.
    pub text_selection: Option<(usize, usize)>,
    /// Of an editable `value`, those that can be seen, in the text's order. Only on macOS.
    pub lines: Vec<AccessLine>,
    pub default_button: bool,
    pub modal: bool,
    pub range: Option<AccessRange>,
    pub actions: Vec<AccessAction>,
}

/// A line as it is drawn, wrapped ones too.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AccessLine {
    /// Bytes of the value, with the line break.
    pub range: Range<usize>,
    /// In the window.
    pub rect: Rect,
    /// What the caret steps over: bytes, the left edge from the line's, and the width.
    pub letters: Vec<(u8, f32, f32)>,
}

/// What a node knows of its value and the limits of it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AccessRange {
    pub value: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub step: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AccessEdit {
    Insert(usize, String),
    Copy(usize, usize),
    Cut(usize, usize),
    Delete(usize, usize),
    Paste(usize),
    /// In place of what is selected by then.
    Replace(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum AccessAction {
    /// Qt field offsets are UTF-16 units. Resolve against the live field.
    Edit(AccessEdit),
    Press,
    Toggle,
    Increase,
    Decrease,
    Focus,
    /// Brings the node into view.
    Show,
    ScrollUp,
    ScrollDown,
    ScrollLeft,
    ScrollRight,
    PreviousPage,
    NextPage,
    /// A number for a node with a range, a text for others. In [`AccessNode::actions`] it's empty.
    SetValue(String),
    /// As [`AccessNode::text_selection`], for a node that has one.
    Select(usize, usize),
}
