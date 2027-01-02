// Ported from dux-qt-runtime (LGPL-3.0-only).
//! What a worker gets to hear of the user's pointer and keyboard.
use super::session::Session;
use super::*;
use dux_quick::scene;
use dux_sandbox::host::Order;
use dux_sandbox::window::{HeldModifiers, Input, Key, Keyboard, WindowOrder};
use dux_scene::{ClipboardKind, Hold, KeyEvent};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

/// The text a worker can paste, and how long the program that has it may take.
const PASTE: usize = 1 << 20;
const PATIENCE: Duration = Duration::from_secs(2);

/// What is on its way to the worker. A key that pastes waits for the clipboard, and all after it for the key.
#[derive(Default)]
pub(super) struct Queue {
    waiting: RefCell<VecDeque<Waiting>>,
    keyboard: RefCell<Option<Keyboard>>,
    /// The surfaces that the pointer and the keyboard were given to.
    pointer: Cell<Option<Key>>,
    focus: Cell<Option<Key>>,
    /// The last press a worker was given: our number of it, and the platform's.
    press: Cell<Option<(u64, Option<u64>)>>,
}
enum Waiting {
    Order(Order),
    /// Its `text` is there once the clipboard was read, or can't be.
    Paste {
        id: u64,
        surface: Key,
        key: u32,
        press: u64,
        text: Option<Option<Arc<str>>>,
        timer: u64,
        _reads: Hold,
    },
}

impl Queue {
    pub fn end(&self, e: &Engine) {
        for waiting in self.waiting.take() {
            if let Waiting::Paste { timer, .. } = waiting {
                e.cancel(timer);
            }
        }
        self.pointer.take();
        self.focus.take();
    }
    /// The platform's number of this press, if it is the last there was in any window of the shell. Without a number where
    /// the platform has none.
    pub fn answers(&self, e: &Engine, press: u64) -> Option<Option<u64>> {
        let (last, platform) = self.press.get()?;
        let is_last = last == press && scene::presses(e) == press && last_press(e) == platform;
        is_last.then_some(platform)
    }
    pub fn has_pointer(&self, surface: Key) -> bool {
        self.pointer.get() == Some(surface)
    }
    pub fn starts_with(&self, keyboard: Option<Keyboard>) {
        self.keyboard.replace(keyboard);
    }
}

fn last_press(e: &Engine) -> Option<u64> {
    dux_quick::host::platform(e)?.last_press()
}
pub(super) fn keyboard(e: &Engine) -> Option<Keyboard> {
    let state = dux_quick::host::platform(e)?.keyboard()?;
    let [depressed, latched, locked, group] = state.modifiers;
    let held = HeldModifiers { depressed, latched, locked, group };
    Some(Keyboard { keymap: Some(state.keymap), held, repeat: state.repeat })
}

impl Session {
    fn queue(&self, order: Order) {
        let mut waiting = self.input.waiting.borrow_mut();
        if waiting.is_empty() {
            std::mem::drop(waiting);
            return self.order(order);
        }
        // The worker only needs to know where the pointer is in the end.
        let moves = |order: &Order| match order {
            Order::Window(WindowOrder::Input { surface, input: Input::PointerMove(..) }) => Some(*surface),
            _ => None,
        };
        if let (Some(Waiting::Order(last)), Some(surface)) = (waiting.back_mut(), moves(&order))
            && moves(last) == Some(surface)
        {
            *last = order;
        } else {
            waiting.push_back(Waiting::Order(order));
        }
    }
    fn give(&self, surface: Key, input: Input) {
        self.queue(Order::Window(WindowOrder::Input { surface, input }));
    }
    /// Sends what waits for no clipboard.
    fn flush(&self) {
        loop {
            let next = {
                let mut waiting = self.input.waiting.borrow_mut();
                if matches!(waiting.front(), Some(Waiting::Paste { text: None, .. })) {
                    return;
                }
                waiting.pop_front()
            };
            match next {
                None => return,
                Some(Waiting::Order(order)) => self.order(order),
                Some(Waiting::Paste { surface, key, press, text, .. }) => {
                    // Without a text it pastes nothing, and not the one before.
                    let pastes = Some(text.flatten().unwrap_or_default());
                    let input = Input::Key { key, pressed: true, press, pastes };
                    self.order_window(WindowOrder::Input { surface, input });
                }
            }
        }
    }

    pub fn point(&self, surface: Key, at: (f64, f64)) {
        if self.input.pointer.replace(Some(surface)) == Some(surface) {
            self.give(surface, Input::PointerMove(at.0, at.1));
        } else {
            self.give(surface, Input::PointerEnter(at.0, at.1));
        }
    }
    pub fn leave(&self, surface: Key) {
        if self.input.has_pointer(surface) {
            self.input.pointer.set(None);
            self.give(surface, Input::PointerLeave);
        }
    }
    pub fn button(&self, e: &Engine, surface: Key, button: u32, pressed: bool) {
        let press = if pressed { self.note_press(e) } else { 0 };
        self.give(surface, Input::Button { button, pressed, press });
    }
    pub fn wheel(&self, surface: Key, wheel: dux_sandbox::window::Wheel) {
        self.give(surface, Input::Wheel(wheel));
    }
    fn note_press(&self, e: &Engine) -> u64 {
        let press = scene::presses(e);
        self.input.press.set(Some((press, last_press(e))));
        press
    }

    /// The worker's keyboard is as the user's is now.
    fn sync_keyboard(&self, e: &Engine) {
        let now = keyboard(e);
        if *self.input.keyboard.borrow() != now {
            self.input.keyboard.replace(now.clone());
            self.queue(Order::Keyboard(now));
        }
    }
    /// It changed without a key. A worker that doesn't have the keyboard hears of the modifiers when it gets it.
    pub fn keyboard_changed(&self, e: &Engine) {
        let is_same = match (&*self.input.keyboard.borrow(), &keyboard(e)) {
            (Some(a), Some(b)) => a.keymap == b.keymap && a.repeat == b.repeat,
            (a, b) => a.is_none() && b.is_none(),
        };
        if self.input.focus.get().is_some() || !is_same {
            self.sync_keyboard(e)
        }
    }
    /// In its turn: a paste before it was of what was there then.
    pub fn clipboard_changed(&self) {
        self.queue(Order::ClipboardChanged)
    }
    pub fn focus(&self, e: &Engine, surface: Key) {
        if self.input.focus.replace(Some(surface)) != Some(surface) {
            self.sync_keyboard(e);
            self.give(surface, Input::KeyboardEnter);
        }
    }
    pub fn focused(&self) -> Option<Key> {
        self.input.focus.get()
    }
    pub fn unfocus(&self, e: &Engine, surface: Key) {
        if self.input.focus.get() != Some(surface) {
            return;
        }
        self.input.focus.set(None);
        // What it was about to paste is no longer its to have.
        for waiting in self.input.waiting.borrow_mut().iter_mut() {
            if let Waiting::Paste { text, timer, _reads, .. } = waiting {
                *text = Some(None);
                *_reads = Box::new(());
                e.cancel(*timer);
            }
        }
        self.flush();
        self.give(surface, Input::KeyboardLeave);
    }
    pub fn key(&self, o: &Obj, surface: Key, key: u32, event: &KeyEvent) {
        let e = o.engine();
        self.sync_keyboard(e);
        if !event.pressed {
            return self.give(surface, Input::Key { key, pressed: false, press: 0, pastes: None });
        }
        let press = self.note_press(e);
        if !pastes(event) {
            return self.give(surface, Input::Key { key, pressed: true, press, pastes: None });
        }
        self.paste(e, surface, key, press);
    }

    /// The shell never waits for the program that has the clipboard, which can take its time or be the worker itself.
    fn paste(&self, e: &Engine, surface: Key, key: u32, press: u64) {
        let (Some(platform), Some(owner)) = (dux_quick::host::platform(e), self.owner.upgrade()) else { return };
        let id = e.next_id();
        let weak = self.owner.clone();
        let timer = e.after(PATIENCE, move || {
            if let Some(o) = there(&weak) {
                pasted(&o, id, None)
            }
        });
        let to = events::target(&owner);
        let done = Box::new(move |data: Option<Vec<u8>>| {
            let text = data.map(|data| Arc::from(String::from_utf8_lossy(&data)));
            to.post(move |o| pasted(o, id, text));
        });
        let clipboard = platform.clipboard(ClipboardKind::Clipboard);
        // The key can come before the word of what it pastes.
        if clipboard.is_news() {
            self.clipboard_changed();
        }
        let reads = clipboard.read("text/plain", PASTE, PATIENCE, done);
        let paste = Waiting::Paste { id, surface, key, press, text: None, timer, _reads: reads };
        self.input.waiting.borrow_mut().push_back(paste);
    }
}

/// The clipboard was read for the key with this number, or can't be.
fn pasted(o: &Obj, paste: u64, got: Option<Arc<str>>) {
    let Some(s) = system::session(o) else { return };
    let mut is_known = false;
    for waiting in s.input.waiting.borrow_mut().iter_mut() {
        if let Waiting::Paste { id, text, timer, _reads, .. } = waiting
            && *id == paste
            && text.is_none()
        {
            *text = Some(got.clone());
            *_reads = Box::new(());
            o.engine().cancel(*timer);
            is_known = true;
        }
    }
    if is_known {
        s.flush()
    }
}

const SHIFT: u32 = 0x0200_0000;
const CONTROL: u32 = 0x0400_0000;
/// The keypad and another keyboard layout don't count.
const IGNORED: u32 = 0x2000_0000 | 0x4000_0000;

fn pastes(event: &KeyEvent) -> bool {
    const INSERT: u32 = 0x0100_0006;
    const PASTE: u32 = 0x0100_00e2;
    let modifiers = event.modifiers.0 & !IGNORED;
    match event.key {
        0x56 => modifiers & !SHIFT == CONTROL,
        INSERT => modifiers == SHIFT,
        PASTE => modifiers == 0,
        _ => false,
    }
}

/// The code of a key in Linux's `input-event-codes.h`.
pub(super) fn code(event: &KeyEvent) -> Option<u32> {
    // Wayland and X11 both report it offset by 8.
    if event.scan_code >= 8 {
        return Some(event.scan_code - 8);
    }
    let key = event.key;
    let after = |first: u32, codes: &[u32]| codes.get(key.checked_sub(first)? as usize).copied();
    // Only what Qt numbers in a row.
    let letters =
        [30, 48, 46, 32, 18, 33, 34, 35, 23, 36, 37, 38, 50, 49, 24, 25, 16, 19, 31, 20, 22, 47, 17, 45, 21, 44];
    let moves = [102, 107, 105, 103, 106, 108, 104, 109];
    let functions = [59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 87, 88];
    let found = match key {
        0x20 => 57,
        0x27 => 40,
        0x2c..=0x2f => [51, 12, 52, 53][(key - 0x2c) as usize],
        0x30 => 11,
        0x31..=0x39 => key - 0x31 + 2,
        0x3b => 39,
        0x3d => 13,
        0x5b..=0x5d => [26, 43, 27][(key - 0x5b) as usize],
        0x60 => 41,
        0x0100_0000 => 1,
        0x0100_0001 => 15,
        0x0100_0003 => 14,
        0x0100_0004 => 28,
        0x0100_0005 => 96,
        0x0100_0006 => 110,
        0x0100_0007 => 111,
        0x0100_0020 => 42,
        0x0100_0021 => 29,
        0x0100_0022 => 125,
        0x0100_0023 => 56,
        0x0100_0024 => 58,
        _ => {
            return after(0x41, &letters)
                .or_else(|| after(0x0100_0010, &moves))
                .or_else(|| after(0x0100_0030, &functions));
        }
    };
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dux_scene::Modifiers;

    fn press(key: u32, modifiers: u32) -> KeyEvent {
        KeyEvent {
            pressed: true,
            key,
            text: String::new(),
            modifiers: Modifiers(modifiers),
            repeat: false,
            scan_code: 0,
            plain: 0,
            time_ms: 0,
        }
    }

    #[test]
    fn only_the_usual_keys_paste() {
        let (v, insert) = (0x56, 0x0100_0006);
        for (key, modifiers, is_paste) in [
            (v, CONTROL, true),
            (v, CONTROL | SHIFT, true),
            (v, 0, false),
            (v, CONTROL | 0x0800_0000, false),
            (0x43, CONTROL, false),
            (insert, SHIFT, true),
            (insert, 0, false),
            (insert, SHIFT | 0x2000_0000, true),
            (insert, SHIFT | CONTROL, false),
        ] {
            assert_eq!(pastes(&press(key, modifiers)), is_paste, "{key:x} {modifiers:x}");
        }
    }

    #[test]
    fn keys_without_a_code_are_known_by_their_name() {
        let code = |key| code(&press(key, 0));
        // A, Z, 1, 0, Left, F11 and F12.
        assert_eq!(
            [0x41, 0x5a, 0x31, 0x30, 0x0100_0012, 0x0100_003a, 0x0100_003b].map(code),
            [30, 44, 2, 11, 105, 87, 88].map(Some)
        );
        assert_eq!(code(0xe9), None);
        assert_eq!(super::code(&KeyEvent { scan_code: 38, ..press(0xe9, 0) }), Some(30));
    }
}
