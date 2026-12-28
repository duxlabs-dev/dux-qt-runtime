//! The calls to Windows that Rune's window layer doesn't make, as safe functions.

#![allow(unsafe_code)]
#![expect(clippy::multiple_unsafe_ops_per_block, reason = "what Windows hands out is made, checked and freed together")]

mod dialog;
mod drags;
mod shell;

use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::rc::Rc;

use dux_scene::Rect;
use windows_sys::Win32::Foundation::{ERROR_SUCCESS, GlobalFree, HGLOBAL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
use windows_sys::Win32::Graphics::Gdi::{
    CombineRgn, CreateDCW, CreateRectRgn, DeleteDC, DeleteObject, GetDeviceCaps, GetMonitorInfoW, HMONITOR, HORZSIZE,
    InvalidateRect, MONITORINFO, RGN_OR, SetWindowRgn, VERTSIZE,
};
use windows_sys::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardFormatNameW, GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetDoubleClickTime, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetCaretBlinkTime, GetClientRect, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId,
    HC_ACTION, HHOOK, KillTimer, MB_OK, MSLLHOOKSTRUCT, SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST,
    SPI_GETKEYBOARDSPEED, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOZORDER, SYSTEM_PARAMETERS_INFO_ACTION, SetTimer,
    SetWindowPos, SetWindowsHookExW, SystemParametersInfoW, UnhookWindowsHookEx, WH_MOUSE_LL, WM_LBUTTONDOWN,
    WM_MBUTTONDOWN, WM_RBUTTONDOWN, WM_XBUTTONDOWN, WindowFromPoint,
};

pub use dialog::{Ask, Closer, Told, open as open_dialog};
pub use drags::{Over, Picture, Target, drag};
pub use shell::{Heard, Helper, Icon, Menu, Tray, end_menu, pointer, small_icon};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn hwnd(window: isize) -> HWND {
    std::ptr::with_exposed_provenance_mut(window as usize)
}

fn rect(r: RECT) -> Rect {
    let [x, y, right, bottom] = [r.left, r.top, r.right, r.bottom].map(f64::from);
    Rect::new(x, y, right - x, bottom - y)
}

/// Whether apps are to look dark. `None` where nobody chose.
pub fn dark_mode() -> Option<bool> {
    let (key, name) =
        (wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"), wide("AppsUseLightTheme"));
    let (mut light, mut size) = (0u32, size_of::<u32>() as u32);
    // SAFETY: both names end in a NUL, and the value is a number of the size that is given.
    let got = unsafe {
        let to = (&raw mut light).cast();
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, null_mut(), to, &mut size)
    };
    (got == ERROR_SUCCESS).then_some(light == 0)
}

/// Of the keys that change what others do, those held now: Shift, Control, Alt and Windows.
pub fn held() -> [bool; 4] {
    // SAFETY: it takes a plain number.
    let down = |key: u16| unsafe { GetAsyncKeyState(key.into()) } < 0;
    [down(VK_SHIFT), down(VK_CONTROL), down(VK_MENU), down(VK_LWIN) || down(VK_RWIN)]
}

pub fn double_click_ms() -> u32 {
    // SAFETY: it takes nothing.
    unsafe { GetDoubleClickTime() }
}

/// How long the caret takes to go and come back. 0 if it stays.
pub fn caret_flash_ms() -> u32 {
    // SAFETY: it takes nothing.
    match unsafe { GetCaretBlinkTime() } {
        u32::MAX => 0,
        half => half * 2,
    }
}

/// Asks for a setting of the system that has the type of `value`.
fn setting<T>(what: SYSTEM_PARAMETERS_INFO_ACTION, mut value: T) -> Option<T> {
    // SAFETY: private to this file, where each caller passes the type that the setting is documented to have.
    let got = unsafe { SystemParametersInfoW(what, size_of::<T>() as u32, (&raw mut value).cast(), 0) };
    (got != 0).then_some(value)
}

/// Repeats a second of a key that is held.
pub fn repeat_rate() -> Option<f64> {
    // From 0, about 2.5 a second, to 31, about 30.
    setting(SPI_GETKEYBOARDSPEED, 0u32).map(|speed| 2.5 + f64::from(speed.min(31)) * 27.5 / 31.0)
}

pub fn less_motion() -> Option<bool> {
    setting(SPI_GETCLIENTAREAANIMATION, 1i32).map(|moves| moves == 0)
}

pub fn more_contrast() -> Option<bool> {
    let ask = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, dwFlags: 0, lpszDefaultScheme: null_mut() };
    setting(SPI_GETHIGHCONTRAST, ask).map(|c| c.dwFlags & HCF_HIGHCONTRASTON != 0)
}

pub fn beep() {
    // SAFETY: it takes a plain number.
    unsafe { MessageBeep(MB_OK) };
}

/// Opens a link or a file with what the user has for it.
pub fn open_url(url: &str) -> bool {
    let (verb, url) = (wide("open"), wide(url));
    // SAFETY: both strings end in a NUL, and the rest may be missing.
    let got = unsafe { ShellExecuteW(null_mut(), verb.as_ptr(), url.as_ptr(), null(), null(), SW_SHOWNORMAL) };
    // Up to 32 it is an error, for the sake of 16-bit Windows.
    got.addr() > 32
}

/// Whether the window with the keyboard is one of this process.
pub fn is_active() -> bool {
    foreground().is_some()
}

/// The window with the keyboard, if it is one of this process.
fn foreground() -> Option<isize> {
    let mut process = 0;
    // SAFETY: it takes nothing.
    let window = unsafe { GetForegroundWindow() };
    // SAFETY: there may be no such window, which leaves the number as it is.
    unsafe { GetWindowThreadProcessId(window, &mut process) };
    (process == std::process::id()).then(|| window.expose_provenance() as isize)
}

/// What a monitor has left beside the taskbar, in pixels.
pub fn work_area(monitor: isize) -> Option<Rect> {
    let monitor: HMONITOR = std::ptr::with_exposed_provenance_mut(monitor as usize);
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: the struct says its size, and a monitor that is gone is an error.
    (unsafe { GetMonitorInfoW(monitor, &mut info) } != 0).then(|| rect(info.rcWork))
}

/// The size of a display such as `\\.\DISPLAY1`.
pub fn millimeters(device: &str) -> Option<(f64, f64)> {
    let device = wide(device);
    // SAFETY: the name ends in a NUL. The context is ours, and only used here.
    unsafe {
        let dc = CreateDCW(device.as_ptr(), device.as_ptr(), null(), null());
        if dc.is_null() {
            return None;
        }
        let size = (GetDeviceCaps(dc, HORZSIZE as i32), GetDeviceCaps(dc, VERTSIZE as i32));
        DeleteDC(dc);
        Some((f64::from(size.0), f64::from(size.1)))
    }
}

/// A window with its frame, in pixels of the desktop.
pub fn frame(window: isize) -> Option<Rect> {
    let mut r = RECT::default();
    // SAFETY: a window that is gone is an error.
    (unsafe { GetWindowRect(hwnd(window), &mut r) } != 0).then(|| rect(r))
}

/// Moves a window with its frame, without raising it.
pub fn set_frame(window: isize, to: Rect) {
    let [x, y, w, h] = [to.x, to.y, to.w, to.h].map(|n| n.round() as i32);
    // SAFETY: a window that is gone is an error.
    unsafe { SetWindowPos(hwnd(window), null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE) };
}

/// Has all of a window's content drawn again.
pub fn invalidate(window: isize) {
    // SAFETY: a window that is gone is an error, and no rectangle stands for all of it.
    unsafe { InvalidateRect(hwnd(window), null(), 0) };
}

/// Clicks elsewhere than here go to what is below. In pixels from the corner of the frame.
pub fn set_region(window: isize, region: Option<&[Rect]>) {
    let pixels = |r: &Rect| [r.x.floor(), r.y.floor(), r.right().ceil(), r.bottom().ceil()].map(|n| n as i32);
    // SAFETY: the parts are ours and go away here. The whole becomes the window's, unless it doesn't take it.
    unsafe {
        let whole = region.map(|region| {
            let whole = CreateRectRgn(0, 0, 0, 0);
            for [x, y, right, bottom] in region.iter().map(pixels) {
                let part = CreateRectRgn(x, y, right, bottom);
                CombineRgn(whole, whole, part, RGN_OR);
                DeleteObject(part);
            }
            whole
        });
        let whole = whole.unwrap_or(null_mut());
        if SetWindowRgn(hwnd(window), whole, 1) == 0 && !whole.is_null() {
            DeleteObject(whole);
        }
    }
}

type Call = Rc<dyn Fn()>;

thread_local! {
    static PRESSED: RefCell<Option<Call>> = const { RefCell::new(None) };
    static TICKED: RefCell<Option<Call>> = const { RefCell::new(None) };
}

fn call(which: &'static std::thread::LocalKey<RefCell<Option<Call>>>) {
    let f = which.with_borrow(Clone::clone);
    f.into_iter().for_each(|f| guard(|| f()));
}

/// A panic must not cross Windows on its way.
fn guard(f: impl FnOnce()) {
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).is_err() {
        std::process::abort();
    }
}

/// Tells of presses that arrive at no window's content in this process: on title bars, the desktop and other programs.
/// One at a time.
pub struct Presses(HHOOK);

impl Presses {
    pub fn new(f: impl Fn() + 'static) -> Option<Self> {
        PRESSED.set(Some(Rc::new(f)));
        // SAFETY: the function has the type of its kind of hook. This kind needs no library, and calls on this thread.
        let hook = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), null_mut(), 0) };
        (!hook.is_null()).then_some(Self(hook))
    }
}

impl Drop for Presses {
    fn drop(&mut self) {
        // SAFETY: the hook is ours, and gone after this.
        unsafe { UnhookWindowsHookEx(self.0) };
        PRESSED.set(None);
    }
}

unsafe extern "system" fn mouse(code: i32, message: WPARAM, event: LPARAM) -> LRESULT {
    let presses = [WM_LBUTTONDOWN, WM_RBUTTONDOWN, WM_MBUTTONDOWN, WM_XBUTTONDOWN];
    if code == HC_ACTION as i32 && presses.contains(&(message as u32)) {
        let event = std::ptr::with_exposed_provenance::<MSLLHOOKSTRUCT>(event as usize);
        // SAFETY: with this code Windows passes such a struct, for as long as the call takes.
        if !in_content(unsafe { (*event).pt }) {
            call(&PRESSED);
        }
    }
    // SAFETY: what came in goes on as it is.
    unsafe { CallNextHookEx(null_mut(), code, message, event) }
}

fn in_content(at: POINT) -> bool {
    let (mut process, mut within, mut size) = (0, at, RECT::default());
    // SAFETY: there may be no window there, or one that goes away meanwhile. All of these say so.
    unsafe {
        let window = WindowFromPoint(at);
        GetWindowThreadProcessId(window, &mut process);
        process == std::process::id()
            && ScreenToClient(window, &mut within) != 0
            && GetClientRect(window, &mut size) != 0
            && (0..size.right).contains(&within.x)
            && (0..size.bottom).contains(&within.y)
    }
}

/// Calls again and again, also while Windows runs a loop of its own for a window that is moved. One at a time.
pub struct Ticks(usize);

impl Ticks {
    pub fn new(ms: u32, f: impl Fn() + 'static) -> Option<Self> {
        TICKED.set(Some(Rc::new(f)));
        // SAFETY: the function has the type of such a timer's.
        let id = unsafe { SetTimer(null_mut(), 0, ms, Some(tick)) };
        (id != 0).then_some(Self(id))
    }
}

impl Drop for Ticks {
    fn drop(&mut self) {
        // SAFETY: the timer is ours, and of this thread as the pointer in `Rc` keeps its function there.
        unsafe { KillTimer(null_mut(), self.0) };
        TICKED.set(None);
    }
}

unsafe extern "system" fn tick(_: HWND, _: u32, _: usize, _: u32) {
    call(&TICKED);
}

/// Goes up with each change of the clipboard.
pub fn clipboard_count() -> u32 {
    // SAFETY: it takes nothing.
    unsafe { GetClipboardSequenceNumber() }
}

/// The window hears of `WM_CLIPBOARDUPDATE` from now on, for as long as it is there.
pub fn watch_clipboard(window: isize) {
    // SAFETY: a window that is gone is an error.
    unsafe { AddClipboardFormatListener(hwnd(window)) };
}

pub fn format_number(name: &str) -> u32 {
    let name = wide(name);
    // SAFETY: the name ends in a NUL.
    unsafe { RegisterClipboardFormatW(name.as_ptr()) }
}

pub fn format_name(format: u32) -> Option<String> {
    let mut name = [0u16; 256];
    // SAFETY: the size is the buffer's.
    let n = unsafe { GetClipboardFormatNameW(format, name.as_mut_ptr(), name.len() as i32) };
    (n > 0).then(|| String::from_utf16_lossy(&name[..n as usize]))
}

/// What a piece of Windows' shared memory holds.
///
/// # Safety
/// It is null or such memory, and nobody frees it meanwhile.
unsafe fn copy(memory: HGLOBAL) -> Option<Vec<u8>> {
    // SAFETY: as promised. The size is what Windows says it is.
    unsafe {
        let at = if memory.is_null() { null_mut() } else { GlobalLock(memory) };
        if at.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(at.cast::<u8>(), GlobalSize(memory)).to_vec();
        GlobalUnlock(memory);
        Some(bytes)
    }
}

/// New shared memory, for the caller to pass on or free.
fn keep(bytes: &[u8]) -> Option<HGLOBAL> {
    // SAFETY: the memory is as large as what is written to it, and nobody else has it yet.
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1));
        let at = if memory.is_null() { null_mut::<c_void>() } else { GlobalLock(memory) };
        if at.is_null() {
            return None;
        }
        at.cast::<u8>().copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
        GlobalUnlock(memory);
        Some(memory)
    }
}

/// The clipboard, which no other program changes while this one has it.
pub struct OpenedClipboard(());

impl OpenedClipboard {
    /// Others may have it for a moment.
    pub fn new() -> Option<Self> {
        for _ in 0..10 {
            // SAFETY: no window has to own it.
            if unsafe { OpenClipboard(null_mut()) } != 0 {
                return Some(Self(()));
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        None
    }

    pub fn formats(&self) -> Vec<u32> {
        // SAFETY: it is open.
        let next = |f: &u32| Some(unsafe { EnumClipboardFormats(*f) }).filter(|f| *f != 0);
        std::iter::successors(next(&0), next).collect()
    }

    /// Only for formats that are kept in memory, which those of pictures for GDI are not.
    pub fn get(&self, format: u32) -> Option<Vec<u8>> {
        // SAFETY: it is open, and stays so until the copy is made.
        unsafe { copy(GetClipboardData(format)) }
    }

    pub fn set(&self, items: &[(u32, Vec<u8>)]) {
        // SAFETY: it is open. Each piece of memory becomes the clipboard's unless it refuses.
        unsafe {
            EmptyClipboard();
            for (format, bytes) in items {
                if let Some(memory) = keep(bytes)
                    && SetClipboardData(*format, memory).is_null()
                {
                    GlobalFree(memory);
                }
            }
        }
    }
}

impl Drop for OpenedClipboard {
    fn drop(&mut self) {
        // SAFETY: it was opened on this thread, which the callers don't leave.
        unsafe { CloseClipboard() };
    }
}
