//! Menus, icons of the tray, and the window that hears of both.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::sync::LazyLock;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NOTIFYICON_VERSION_4,
    NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
    DestroyWindow, EndMenu, GetCursorPos, GetSystemMetrics, HICON, HMENU, LR_DEFAULTCOLOR, MF_CHECKED, MF_GRAYED,
    MF_POPUP, MF_SEPARATOR, MF_STRING, PostMessageW, RegisterClassW, RegisterWindowMessageW, SM_CXSMICON,
    SetForegroundWindow, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx, WM_APP, WM_NULL, WNDCLASSW,
    WS_EX_TOOLWINDOW, WS_POPUP,
};

use super::{foreground, guard, hwnd, wide};

const TRAY: u32 = WM_APP + 1;
const SOON: u32 = WM_APP + 2;

/// Explorer started again and has forgotten all icons.
static TASKBAR_MADE: LazyLock<u32> = LazyLock::new(|| {
    let name = wide("TaskbarCreated");
    // SAFETY: the name ends in a NUL.
    unsafe { RegisterWindowMessageW(name.as_ptr()) }
});

pub enum Heard {
    /// `message` is what the mouse did, at this pixel of the desktop.
    Tray {
        number: u16,
        message: u32,
        at: (i32, i32),
    },
    TaskbarMade,
}

type Hear = Rc<dyn Fn(Heard)>;

thread_local! {
    static HEAR: RefCell<Option<Hear>> = const { RefCell::new(None) };
    static WAITING: RefCell<VecDeque<Box<dyn FnOnce()>>> = const { RefCell::new(VecDeque::new()) };
}

/// A window that is never shown. One at a time.
pub struct Helper(HWND);

impl Helper {
    pub fn new(hear: impl Fn(Heard) + 'static) -> Option<Self> {
        LazyLock::force(&TASKBAR_MADE);
        HEAR.set(Some(Rc::new(hear)));
        let class = wide("dux-rune helper");
        // SAFETY: the function has the type of a window's, and the class' name outlives both calls. A class that is
        // there already is this one.
        let window = unsafe {
            let program = GetModuleHandleW(null());
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(helper),
                hInstance: program,
                lpszClassName: class.as_ptr(),
                ..Default::default()
            });
            let (none, name) = (null_mut(), class.as_ptr());
            // Not one for messages only, which wouldn't hear of the taskbar.
            CreateWindowExW(WS_EX_TOOLWINDOW, name, null(), WS_POPUP, 0, 0, 0, 0, none, none, program, null())
        };
        (!window.is_null()).then_some(Self(window))
    }

    /// Runs it from the loop, outside of what runs now.
    pub fn soon(&self, f: impl FnOnce() + 'static) {
        WAITING.with_borrow_mut(|w| w.push_back(Box::new(f)));
        // SAFETY: the window is ours.
        unsafe { PostMessageW(self.0, SOON, 0, 0) };
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        // SAFETY: the window is ours, of this thread, and gone after this.
        unsafe { DestroyWindow(self.0) };
        HEAR.set(None);
        WAITING.take();
    }
}

unsafe extern "system" fn helper(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let hear = |what| {
        if let Some(f) = HEAR.with_borrow(Clone::clone) {
            guard(|| f(what));
        }
    };
    match message {
        TRAY => {
            // Two halves in each, where the place has signs.
            let (low, high) = (|n: usize| n as u16, |n: usize| (n >> 16) as u16);
            let at = (i32::from(low(w) as i16), i32::from(high(w) as i16));
            hear(Heard::Tray { number: high(l as usize), message: low(l as usize).into(), at });
        }
        SOON => {
            let next = WAITING.with_borrow_mut(VecDeque::pop_front);
            next.into_iter().for_each(guard);
        }
        m if m == *TASKBAR_MADE => hear(Heard::TaskbarMade),
        // SAFETY: what came in goes on as it is.
        _ => return unsafe { DefWindowProcW(window, message, w, l) },
    }
    0
}

pub struct Menu(HMENU);

impl Menu {
    pub fn new() -> Self {
        // SAFETY: it takes nothing. Without a menu the calls below are errors.
        Self(unsafe { CreatePopupMenu() })
    }

    pub fn separator(&self) {
        // SAFETY: a separator has no text.
        unsafe { AppendMenuW(self.0, MF_SEPARATOR, 0, null()) };
    }

    pub fn item(&self, number: u32, text: &str, enabled: bool, checked: bool) {
        let text = wide(text);
        // SAFETY: the text ends in a NUL, and is copied.
        unsafe { AppendMenuW(self.0, MF_STRING | state(enabled, checked), number as usize, text.as_ptr()) };
    }

    pub fn submenu(&self, mut menu: Self, text: &str, enabled: bool) {
        let text = wide(text);
        let flags = MF_POPUP | MF_STRING | state(enabled, false);
        // SAFETY: as above. The other menu becomes this one's, unless it doesn't take it.
        if unsafe { AppendMenuW(self.0, flags, menu.0.expose_provenance(), text.as_ptr()) } != 0 {
            menu.0 = null_mut();
        }
    }

    /// Shows it until something is chosen, for which it runs a loop of its own. 0 if nothing was. The menu closes with
    /// a press elsewhere only if its owner has the keyboard, so the helper takes it where no window of ours has.
    pub fn choose(&self, owner: Option<isize>, helper: &Helper, at: (i32, i32)) -> u32 {
        let owner = owner.or_else(foreground).map(hwnd);
        // SAFETY: the menu is there until this returns, and the windows are this thread's.
        unsafe {
            if owner.is_none() {
                SetForegroundWindow(helper.0);
            }
            let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON;
            let chosen = TrackPopupMenuEx(self.0, flags, at.0, at.1, owner.unwrap_or(helper.0), null());
            // Or the next menu of the tray would close at once, as documented.
            PostMessageW(helper.0, WM_NULL, 0, 0);
            chosen as u32
        }
    }
}

impl Drop for Menu {
    fn drop(&mut self) {
        // SAFETY: it is ours, with those in it. One that became part of another is none, which is an error.
        unsafe { DestroyMenu(self.0) };
    }
}

fn state(enabled: bool, checked: bool) -> u32 {
    (if enabled { 0 } else { MF_GRAYED }) | if checked { MF_CHECKED } else { 0 }
}

/// Closes the menu that shows, if one does.
pub fn end_menu() {
    // SAFETY: it takes nothing.
    unsafe { EndMenu() };
}

pub fn pointer() -> (i32, i32) {
    let mut at = POINT::default();
    // SAFETY: the point is ours, and stays as it is where the desktop isn't ours to ask.
    unsafe { GetCursorPos(&mut at) };
    (at.x, at.y)
}

/// The side of an icon in the tray, in pixels.
pub fn small_icon() -> u32 {
    // SAFETY: it takes a plain number.
    unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16) as u32
}

pub struct Icon(HICON);

impl Icon {
    /// From what an `.ico` has for one picture.
    pub fn new(bytes: &[u8], size: u32) -> Option<Self> {
        let (version, size) = (0x3_0000, size as i32);
        // SAFETY: the length is that of the bytes, which are copied.
        let icon = unsafe {
            CreateIconFromResourceEx(bytes.as_ptr(), bytes.len() as u32, 1, version, size, size, LR_DEFAULTCOLOR)
        };
        (!icon.is_null()).then_some(Self(icon))
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: it is ours, and Explorer has a copy.
        unsafe { DestroyIcon(self.0) };
    }
}

/// An icon in the tray.
pub struct Tray {
    window: HWND,
    number: u16,
}

impl Tray {
    pub fn new(helper: &Helper, number: u16) -> Self {
        Self { window: helper.0, number }
    }

    /// Whether Explorer took it. Without one there is no tray.
    pub fn show(&self, icon: Option<&Icon>, tip: &str) -> bool {
        let mut data = self.data();
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        data.uCallbackMessage = TRAY;
        data.hIcon = icon.map_or(null_mut(), |i| i.0);
        // The last stays the NUL.
        let room = data.szTip.len() - 1;
        for (to, c) in data.szTip.iter_mut().zip(tip.encode_utf16().take(room)) {
            *to = c;
        }
        // SAFETY: the struct says its size, and is copied.
        unsafe {
            if Shell_NotifyIconW(NIM_MODIFY, &data) != 0 {
                return true;
            }
            data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            Shell_NotifyIconW(NIM_ADD, &data) != 0 && Shell_NotifyIconW(NIM_SETVERSION, &data) != 0
        }
    }

    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window,
            uID: self.number.into(),
            ..Default::default()
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // SAFETY: the struct says its size. One that isn't there is an error.
        unsafe { Shell_NotifyIconW(NIM_DELETE, &self.data()) };
    }
}
