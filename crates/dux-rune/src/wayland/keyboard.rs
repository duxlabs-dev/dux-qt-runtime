//! The keyboard: layouts, repeat and compose.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::os::fd::OwnedFd;
use std::sync::Arc;
use std::time::{Duration, Instant};

use dux_scene::{AppEvent, ImeEvent, InputEvent, KeyEvent, KeyboardState, Modifiers};
use kbvm::lookup::LookupTable;
use kbvm::xkb::compose::{ComposeTable, FeedResult, State as Composing};
use kbvm::xkb::{Context, diagnostic::Diagnostic};
use kbvm::{Components, GroupIndex, Keycode, Keysym, ModifierMask, syms};
use rune_wayland::protocol::{
    wl_callback::{self, WlCallback},
    wl_keyboard::{self, KeyState, WlKeyboard},
};
use rune_wayland::{Connection, Dispatch, Proxy, QueueHandle, WEnum};

use super::link::State;
use super::seat::By;
use super::window::Of;
use super::{RunePlatform, keys};

/// Until the compositor says otherwise.
const DELAY: i32 = 400;
const RATE: i32 = 25;
/// As Qt numbers it.
const ESCAPE: u32 = 0x0100_0000;
/// For a compositor that leaves the keyboard with a panel that gave it back.
const HOLD: Duration = Duration::from_millis(500);

enum Layout {
    /// Many programs never see a key, so it is read when the first comes.
    Unread,
    Read(LookupTable),
}

struct Repeat {
    code: u32,
    at: Instant,
    event: KeyEvent,
}

#[derive(Default)]
struct Compose {
    /// `None` inside for a locale without one.
    table: Option<Option<(ComposeTable, Composing)>>,
    busy: bool,
}

enum Composed {
    Nothing,
    Pending,
    Text(String),
}

impl Compose {
    fn feed(&mut self, sym: Keysym) -> Composed {
        // Reading the table takes long. Only these begin a sequence in the ones that ship.
        let begins = (syms::dead_grave..=syms::dead_longsolidusoverlay).contains(&sym) || sym == syms::Multi_key;
        if !self.busy && !begins {
            return Composed::Nothing;
        }
        let table = self.table.get_or_insert_with(|| {
            let context = Context::builder().build();
            let table = context.compose_table_builder().build(Vec::<Diagnostic>::new())?;
            let state = table.create_state();
            Some((table, state))
        });
        let Some((table, state)) = table else { return Composed::Nothing };
        match table.feed(state, sym) {
            Some(FeedResult::Pending) => {
                self.busy = true;
                Composed::Pending
            }
            Some(FeedResult::Composed { string, keysym }) => {
                self.busy = false;
                let text = string.map(String::from).or_else(|| keysym?.char().map(String::from));
                Composed::Text(text.unwrap_or_default())
            }
            Some(FeedResult::Aborted) => {
                self.busy = false;
                Composed::Nothing
            }
            None => Composed::Nothing,
        }
    }

    fn reset(&mut self) {
        self.busy = false;
        if let Some(Some((table, state))) = &mut self.table {
            *state = table.create_state();
        }
    }
}

#[derive(Default)]
pub(crate) struct Keyboard {
    wl: RefCell<Option<WlKeyboard>>,
    layout: RefCell<Option<Layout>>,
    /// The layout as the compositor sent it.
    keymap: RefCell<Option<Arc<[u8]>>>,
    held: Cell<Components>,
    pub focus: Cell<Option<Of>>,
    /// A new keyboard is in no window until the compositor says so, which isn't a loss of focus.
    entered: Cell<bool>,
    /// It left the window in focus. Another may get it before the compositor answers.
    leaving: Cell<bool>,
    /// The window it came to, until the compositor answers: as in Qt, the press that brought it there comes first.
    entering: Cell<Option<Of>>,
    /// It was unplugged right after it left.
    lost: Cell<bool>,
    /// Keys a second, and milliseconds before the first.
    pace: Cell<(i32, i32)>,
    repeat: RefCell<Option<Repeat>>,
    compose: RefCell<Compose>,
    /// Keys whose press the runtime never saw.
    eaten: RefCell<BTreeSet<u32>>,
    held_back: RefCell<HeldBack>,
    /// What it was for the key that is told late now.
    back_then: RefCell<Option<Then>>,
}

/// How things were when a key came that is told later.
struct Then {
    keyboard: Option<KeyboardState>,
    press: Option<u64>,
}

/// Typed into a panel that gave the keyboard back. Opening it again clears its field, so these come after.
#[derive(Default)]
struct HeldBack {
    events: Vec<(Of, InputEvent, Then)>,
    until: Option<Instant>,
    /// Escape went to a panel, which may put off closing.
    escaped: bool,
}

impl Keyboard {
    pub fn set(&self, wl: Option<WlKeyboard>) {
        if let Some(old) = self.wl.replace(wl)
            && old.version() >= 3
        {
            old.release();
        }
        self.held_back.take();
        self.focus.set(None);
        self.entering.set(None);
        self.entered.set(false);
        if self.leaving.take() {
            self.lost.set(true);
        }
        self.repeat.take();
        self.held.set(Components::default());
        self.eaten.borrow_mut().clear();
        self.pace.set((RATE, DELAY));
    }

    /// As the compositor told of it. While a key is handled, as it was for that one.
    pub fn state(&self) -> Option<KeyboardState> {
        if let Some(then) = &*self.back_then.borrow() {
            return then.keyboard.clone();
        }
        let keymap = self.keymap.borrow().clone().filter(|_| self.is_there())?;
        let held = self.held.get();
        let modifiers = [held.mods_pressed.0, held.mods_latched.0, held.mods_locked.0, held.group_locked.0];
        Some(KeyboardState { keymap, modifiers, repeat: self.pace.get() })
    }

    /// The press that was the last for the key that is told late now.
    pub fn late_press(&self) -> Option<Option<u64>> {
        self.back_then.borrow().as_ref().map(|then| then.press)
    }

    /// The time until a held key is typed again, and from then on.
    fn paces(&self) -> Option<(Duration, Duration)> {
        let (rate, delay) = self.pace.get();
        let every = Duration::from_secs(1).checked_div(u32::try_from(rate).ok()?)?;
        Some((Duration::from_millis(delay.max(0) as u64), every))
    }

    pub fn is_there(&self) -> bool {
        self.wl.borrow().is_some()
    }

    /// Whether its focus tells which window is active.
    pub fn tells_focus(&self) -> bool {
        self.entered.get()
    }

    /// Whether the last keyboard went and took the focus along. Tells it once.
    pub fn lost_focus(&self) -> bool {
        self.lost.take()
    }

    pub fn modifiers(&self) -> Modifiers {
        keys::modifiers(self.held.get().mods)
    }

    /// When a held key is typed again.
    pub fn next(&self) -> Option<Instant> {
        self.repeat.borrow().as_ref().map(|r| r.at).into_iter().chain(self.held_back.borrow().until).min()
    }

    pub fn repeat(&self, platform: &RunePlatform, now: Instant) -> bool {
        let Some((_, every)) = self.paces() else { return false };
        let event = {
            let mut repeat = self.repeat.borrow_mut();
            let Some(r) = repeat.as_mut().filter(|r| r.at <= now) else { return false };
            // After a stall it goes on from here and doesn't catch up.
            r.at = (r.at + every).max(now);
            r.event.time_ms += every.as_millis() as u64;
            r.event.clone()
        };
        // Qt lets go of the key each time.
        self.send(platform, KeyEvent { pressed: false, repeat: true, ..event.clone() });
        self.send(platform, KeyEvent { repeat: true, ..event });
        true
    }

    fn send(&self, platform: &RunePlatform, event: KeyEvent) {
        self.input(platform, InputEvent::Key(event));
    }

    fn input(&self, platform: &RunePlatform, event: InputEvent) {
        let Some(w) = platform.typed_into() else { return };
        let released = matches!(event, InputEvent::Key(KeyEvent { pressed: false, .. }));
        let escape = matches!(event, InputEvent::Key(KeyEvent { pressed: true, key: ESCAPE, .. }));
        let mut back = self.held_back.borrow_mut();
        // The key that closed the panel is still let go there.
        if (back.until.is_some() || !released && (back.escaped || w.gave_keyboard_back()))
            && let Some(of) = w.life()
        {
            back.until.get_or_insert_with(|| Instant::now() + HOLD);
            back.events.push((
                of,
                event,
                Then { keyboard: self.state(), press: dux_scene::Platform::last_press(platform) },
            ));
            return;
        }
        back.escaped |= escape && w.takes_keyboard();
        drop(back);
        w.handler.input(event);
    }

    pub fn held_too_long(&self, now: Instant) -> bool {
        self.held_back.borrow().until.is_some_and(|at| at <= now)
    }

    /// Tells what was held back, unless the panel may still open again or isn't done opening.
    pub fn deliver(&self, platform: &RunePlatform, settled: bool) -> bool {
        let waits = {
            let mut back = self.held_back.borrow_mut();
            back.escaped &= !settled;
            let Some((of, ..)) = back.events.last() else { return false };
            let stays = !self.leaving.get() && self.focus.get() == Some(*of);
            stays && platform.alive(of).is_some_and(|w| w.gave_keyboard_back())
        };
        if (waits || !settled) && !self.held_too_long(Instant::now()) {
            return false;
        }
        for (of, event, then) in self.held_back.take().events {
            if let Some(w) = platform.alive(&of) {
                self.back_then.replace(Some(then));
                w.handler.input(event);
            }
        }
        // Who followed the keys so far knows it as it was for the last of them, which can be a modifier on its way up.
        if self.back_then.take().is_some_and(|last| last.keyboard != self.state()) {
            platform.app_event(AppEvent::KeyboardChanged);
        }
        true
    }

    fn look_up(&self, platform: &RunePlatform, code: u32) -> Option<Found> {
        let mut layout = self.layout.borrow_mut();
        if let (Some(Layout::Unread), Some(text)) = (&*layout, &*self.keymap.borrow()) {
            match read(text) {
                Ok(table) => *layout = Some(Layout::Read(table)),
                Err(e) => {
                    platform.complain(&format!("the keyboard's layout can't be read: {e}"));
                    *layout = None;
                }
            }
        }
        let Some(Layout::Read(table)) = &*layout else { return None };
        let held = self.held.get();
        let key = Keycode::from_evdev(code);
        let found = table.lookup(held.group, held.mods, key).into_iter().next();
        let (sym, text) = found.map_or((syms::NoSymbol, None), |p| (p.keysym(), p.char()));
        let unshifted = table.lookup(held.group, held.mods & !ModifierMask::SHIFT, key).into_iter().next();
        let plain = unshifted.map_or(syms::NoSymbol, |p| p.keysym());
        Some(Found { sym, plain, text, repeats: table.repeats(key) })
    }

    fn key(&self, platform: &RunePlatform, code: u32, pressed: bool, time_ms: u64) {
        if !pressed {
            let mut repeat = self.repeat.borrow_mut();
            if repeat.as_ref().is_some_and(|r| r.code == code) {
                *repeat = None;
            }
        }
        let Some(found) = self.look_up(platform, code) else { return };
        let key = keys::code(found.sym);
        let own = keys::modifier_of(key);
        let mut modifiers = self.modifiers();
        modifiers = if pressed { modifiers.with(own) } else { Modifiers(modifiers.0 & !own.0) };
        if found.sym.is_keypad() {
            modifiers = modifiers.with(Modifiers::KEYPAD);
        }
        if !pressed && self.eaten.borrow_mut().remove(&code) {
            return;
        }
        if pressed && self.composes(platform, found.sym) {
            self.eaten.borrow_mut().insert(code);
            return;
        }
        let event = KeyEvent {
            pressed,
            key,
            text: found.text.map(String::from).unwrap_or_default(),
            modifiers,
            repeat: false,
            // X11's numbers, which are 8 ahead of the kernel's.
            scan_code: code + 8,
            plain: keys::code(found.plain),
            time_ms,
        };
        if pressed
            && found.repeats
            && let Some((delay, _)) = self.paces()
        {
            *self.repeat.borrow_mut() = Some(Repeat { code, at: Instant::now() + delay, event: event.clone() });
        }
        self.send(platform, event);
    }

    /// Whether the press went into a compose sequence. Those only make sense where text is edited.
    fn composes(&self, platform: &RunePlatform, sym: Keysym) -> bool {
        if !platform.typed_into().is_some_and(|w| w.edits_text()) {
            return false;
        }
        let composed = self.compose.borrow_mut().feed(sym);
        match composed {
            Composed::Nothing => false,
            Composed::Pending => true,
            Composed::Text(text) => {
                self.input(platform, InputEvent::Ime(ImeEvent::Commit(text)));
                true
            }
        }
    }

    /// Only a focus change still waiting for the press that brought it needs a round trip.
    fn enter(&self, of: Option<Of>) -> bool {
        self.leaving.set(false);
        self.entering.set(of);
        if self.focus.get() == of {
            self.arrive();
        }
        self.entering.get().is_some()
    }

    /// The window it came to has the focus.
    fn arrive(&self) {
        if let Some(of) = self.entering.take() {
            self.entered.set(true);
            self.focus.set(Some(of));
        }
    }

    fn leave(&self) {
        // One it left at once never had the focus, but the keyboard's focus is known from then on.
        if self.entering.take().is_some() {
            self.entered.set(true);
        }
        self.leaving.set(true);
        self.repeat.take();
        self.eaten.borrow_mut().clear();
        self.compose.borrow_mut().reset();
    }
}

struct Found {
    sym: Keysym,
    /// Without Shift.
    plain: Keysym,
    text: Option<char>,
    repeats: bool,
}

fn read(text: &[u8]) -> Result<LookupTable, String> {
    let context = Context::builder().build();
    let keymap = context.keymap_from_bytes(Vec::<Diagnostic>::new(), None, text).map_err(|e| e.to_string())?;
    Ok(keymap.to_builder().build_lookup_table())
}

/// Reads without a mapping, which another process could cut short under us.
fn receive(fd: &OwnedFd, size: u32) -> rustix::io::Result<Vec<u8>> {
    let mut text = vec![0; size as usize];
    let mut done = 0;
    while done < text.len() {
        match rustix::io::pread(fd, &mut text[done..], done as u64)? {
            0 => break,
            n => done += n,
        }
    }
    text.truncate(done);
    if text.last() == Some(&0) {
        text.pop();
    }
    Ok(text)
}

/// The compositor's answer after the keyboard left a window or came to one.
struct Went;

impl Dispatch<WlCallback, Went> for State {
    fn event(state: &mut Self, _: &WlCallback, _: wl_callback::Event, _: &Went, _: &Connection, _: &QueueHandle<Self>) {
        let Some(seat) = state.platform.seat() else { return };
        if seat.keyboard.leaving.take() {
            seat.keyboard.focus.set(None);
        }
        seat.keyboard.arrive();
    }
}

impl Dispatch<WlKeyboard, ()> for State {
    fn event(
        state: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        connection: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        use wl_keyboard::Event as E;
        let platform = &state.platform;
        let Some(seat) = platform.seat() else { return };
        let k = &seat.keyboard;
        let tells = matches!(event, E::Keymap { .. } | E::Modifiers { .. } | E::RepeatInfo { .. });
        let before = tells.then(|| k.state());
        match event {
            E::Keymap { format: WEnum::Value(wl_keyboard::KeymapFormat::XkbV1), fd, size } => {
                match receive(&fd, size) {
                    Ok(text) => {
                        *k.layout.borrow_mut() = Some(Layout::Unread);
                        *k.keymap.borrow_mut() = Some(text.into());
                        k.compose.borrow_mut().reset();
                    }
                    Err(e) => platform.complain(&format!("no keyboard layout: {e}")),
                }
            }
            E::Keymap { .. } => {
                k.layout.take();
                k.keymap.take();
            }
            E::Enter { surface, .. } => {
                if k.enter(Of::surface(&surface)) {
                    connection.display().sync(queue, Went);
                }
            }
            E::Leave { .. } => {
                k.leave();
                connection.display().sync(queue, Went);
            }
            E::Modifiers { mods_depressed, mods_latched, mods_locked, group, .. } => {
                let mut held = k.held.get();
                held.mods_pressed = ModifierMask(mods_depressed);
                held.mods_latched = ModifierMask(mods_latched);
                held.mods_locked = ModifierMask(mods_locked);
                held.group_locked = GroupIndex(group);
                held.update_effective();
                k.held.set(held);
            }
            E::Key { serial, time, key, state: WEnum::Value(now) } => {
                seat.note_input(serial, k.entering.get().or(k.focus.get()));
                match now {
                    KeyState::Pressed => seat.note_press(platform, serial, By::Key(key)),
                    KeyState::Released => seat.note_key_release(serial, key),
                    _ => {}
                }
                k.arrive();
                if let Some(w) = platform.typed_into().filter(|w| !w.is_active()) {
                    platform.focus_windows(Some(&w));
                }
                k.key(platform, key, now == KeyState::Pressed, time.into());
            }
            E::RepeatInfo { rate, delay } => {
                k.pace.set((rate.max(0), delay.max(0)));
                if rate <= 0 {
                    k.repeat.take();
                }
            }
            _ => {}
        }
        if before.is_some_and(|before| before != k.state()) {
            platform.app_event(AppEvent::KeyboardChanged);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returning_to_the_focused_surface_needs_no_round_trip() {
        let k = Keyboard::default();
        let panel = Some(Of::default());
        assert!(k.enter(panel));
        k.arrive();
        k.leave();
        assert!(!k.enter(panel));
        assert_eq!(k.focus.get(), panel);
        assert!(!k.leaving.get());
        assert!(k.entering.get().is_none());
    }

    #[test]
    fn sequences_compose() {
        let mut c = Compose::default();
        assert!(matches!(c.feed(syms::e), Composed::Nothing));
        assert!(c.table.is_none(), "nothing was read yet");
        let context = Context::builder().build();
        let mut table = context.compose_table_builder();
        table.buffer("<dead_acute> <e> : \"é\" eacute\n");
        let table = table.build(Vec::<Diagnostic>::new()).unwrap();
        let state = table.create_state();
        c.table = Some(Some((table, state)));
        assert!(matches!(c.feed(syms::dead_acute), Composed::Pending));
        assert!(matches!(c.feed(syms::Shift_L), Composed::Nothing));
        assert!(matches!(c.feed(syms::e), Composed::Text(t) if t == "é"));
        assert!(matches!(c.feed(syms::e), Composed::Nothing));
        assert!(matches!(c.feed(syms::dead_acute), Composed::Pending));
        assert!(matches!(c.feed(syms::F1), Composed::Nothing));
    }
}
