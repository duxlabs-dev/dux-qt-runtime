//! Input methods: the caret and the text around it go out, compositions and commits come in.

use std::cell::{Cell, RefCell};

use dux_scene::{ImeEvent, ImeState, InputEvent};
use rune_wayland::protocol::wl_seat::WlSeat;
use rune_wayland::wp::text_input::zv3::client::{
    zwp_text_input_manager_v3::ZwpTextInputManagerV3,
    zwp_text_input_v3::{self, ChangeCause, ContentHint, ContentPurpose, ZwpTextInputV3},
};
use rune_wayland::{Connection, Dispatch, QueueHandle, delegate_noop};

use super::RunePlatform;
use super::link::{Link, State};
use super::units;
use super::window::Of;

/// The protocol's limit on a message is 4096.
const AROUND: usize = 4000;

#[derive(Default)]
struct Heard {
    preedit: Option<(String, Option<usize>)>,
    commit: Option<String>,
    delete: (usize, usize),
}

#[derive(Default)]
pub(crate) struct TextInput {
    wl: Option<ZwpTextInputV3>,
    entered: Cell<Option<Of>>,
    /// What the compositor was last told, while it is on.
    told: RefCell<Option<ImeState>>,
    heard: RefCell<Heard>,
    composing: Cell<bool>,
    /// The next change is the input method's own doing.
    caused: Cell<bool>,
}

impl TextInput {
    pub fn new(link: &Link, seat: &WlSeat) -> Self {
        let wl = link.text_inputs.as_ref().map(|m| m.get_text_input(seat, &link.qh, ()));
        Self { wl, ..Self::default() }
    }

    pub fn release(&self) {
        if let Some(wl) = &self.wl {
            wl.destroy();
        }
    }

    /// Tells the compositor what changed since the last time.
    pub fn sync(&self, platform: &RunePlatform) {
        let Some(wl) = &self.wl else { return };
        let window = self.entered.get().and_then(|_| platform.typed_into());
        let now = window.as_ref().and_then(|w| w.ime());
        let mut told = self.told.borrow_mut();
        let caused = self.caused.replace(false);
        if *told == now {
            return;
        }
        let Some(state) = now else {
            *told = None;
            self.composing.set(false);
            wl.disable();
            wl.commit();
            return;
        };
        // The field ended what the input method still composes: another has the focus, or its text was set.
        if self.composing.get() && !state.composing {
            self.composing.set(false);
            *told = None;
            wl.disable();
            wl.commit();
        }
        let old = told.as_ref();
        if old.is_none() {
            wl.enable();
        }
        if old.is_none_or(|o| o.hints != state.hints) {
            let (hint, purpose) = content(state.hints);
            wl.set_content_type(hint, purpose);
        }
        if state.hints & (hints::HIDDEN | hints::SENSITIVE) == 0
            && old.is_none_or(|o| (&o.text, o.cursor, o.anchor) != (&state.text, state.cursor, state.anchor))
        {
            let (text, cursor, anchor) = around(&state);
            wl.set_surrounding_text(text.into(), cursor as i32, anchor as i32);
            wl.set_text_change_cause(if caused { ChangeCause::InputMethod } else { ChangeCause::Other });
        }
        let origin = window.map(|w| w.origin()).unwrap_or_default();
        let c = units::times(state.caret.translate(origin.x, origin.y), units::zoom());
        wl.set_cursor_rectangle(c.x as i32, c.y as i32, (c.w as i32).max(1), (c.h as i32).max(1));
        wl.commit();
        *told = Some(state);
    }

    fn done(&self, platform: &RunePlatform) {
        let heard = self.heard.take();
        let Some(w) = platform.typed_into().filter(|w| w.edits_text()) else { return };
        let say = |e: ImeEvent| {
            w.handler.input(InputEvent::Ime(e));
        };
        self.caused.set(true);
        // A cursor-only preedit is visible to QML, but there is no string
        // for the compositor to cancel on leave.
        let composed = self.composing.replace(heard.preedit.as_ref().is_some_and(|(text, _)| !text.is_empty()));
        let (before, after) = heard.delete;
        let deletes = before + after > 0;
        // An empty preedit can finish existing composition, but alone it
        // does not start one (even with a cursor at zero).
        if !composed && !deletes && heard.commit.is_none() && heard.preedit.as_ref().is_some_and(|(s, _)| s.is_empty())
        {
            return;
        }
        if composed && (deletes || heard.commit.is_none() && heard.preedit.is_none()) {
            say(ImeEvent::Preedit { text: String::new(), caret: None });
        }
        if deletes {
            say(ImeEvent::Delete { before, after });
        }
        if let Some(text) = heard.commit {
            // A Wayland commit on its own still supplies a preedit cursor.
            say(if heard.preedit.is_none() && !text.is_empty() {
                ImeEvent::CommitWithCursor(text)
            } else {
                ImeEvent::Commit(text)
            });
        }
        if let Some((text, caret)) = heard.preedit {
            say(ImeEvent::Preedit { text, caret });
        }
    }
}

/// `Qt.InputMethodHints`.
mod hints {
    pub const HIDDEN: u32 = 0x1;
    pub const SENSITIVE: u32 = 0x2;
    pub const NO_AUTO_UPPERCASE: u32 = 0x4;
    pub const PREFER_NUMBERS: u32 = 0x8;
    pub const PREFER_UPPERCASE: u32 = 0x10;
    pub const PREFER_LOWERCASE: u32 = 0x20;
    pub const NO_PREDICTION: u32 = 0x40;
    pub const DATE: u32 = 0x80;
    pub const TIME: u32 = 0x100;
    pub const PREFER_LATIN: u32 = 0x200;
    pub const MULTI_LINE: u32 = 0x400;
    pub const DIGITS: u32 = 0x1_0000;
    pub const NUMBERS: u32 = 0x2_0000;
    pub const UPPERCASE: u32 = 0x4_0000;
    pub const LOWERCASE: u32 = 0x8_0000;
    pub const DIALABLE: u32 = 0x10_0000;
    pub const EMAIL: u32 = 0x20_0000;
    pub const URL: u32 = 0x40_0000;
    pub const LATIN: u32 = 0x80_0000;
}

fn content(asked: u32) -> (ContentHint, ContentPurpose) {
    use ContentHint as H;
    use hints as q;
    let has = |bits: u32| asked & bits != 0;
    let pairs = [
        (!has(q::NO_PREDICTION | q::HIDDEN | q::SENSITIVE), H::Completion | H::Spellcheck),
        (has(q::HIDDEN), H::HiddenText),
        (has(q::HIDDEN | q::SENSITIVE), H::SensitiveData),
        (has(q::PREFER_UPPERCASE | q::UPPERCASE), H::Uppercase),
        (has(q::PREFER_LOWERCASE | q::LOWERCASE | q::NO_AUTO_UPPERCASE), H::Lowercase),
        (has(q::PREFER_LATIN | q::LATIN), H::Latin),
        (has(q::MULTI_LINE), H::Multiline),
    ];
    let hint = pairs.into_iter().filter(|p| p.0).fold(H::None, |all, p| all | p.1);
    let purpose = match () {
        () if has(q::HIDDEN) => ContentPurpose::Password,
        () if has(q::EMAIL) => ContentPurpose::Email,
        () if has(q::URL) => ContentPurpose::Url,
        () if has(q::DIALABLE) => ContentPurpose::Phone,
        () if has(q::DIGITS) => ContentPurpose::Digits,
        () if has(q::NUMBERS | q::PREFER_NUMBERS) => ContentPurpose::Number,
        () if has(q::DATE) && has(q::TIME) => ContentPurpose::Datetime,
        () if has(q::DATE) => ContentPurpose::Date,
        () if has(q::TIME) => ContentPurpose::Time,
        () => ContentPurpose::Normal,
    };
    (hint, purpose)
}

/// As much of the text around the caret as fits, with the caret and the selection's other end in it.
fn around(state: &ImeState) -> (&str, usize, usize) {
    let text = &state.text;
    if text.len() <= AROUND {
        return (text, state.cursor, state.anchor);
    }
    let edge = |mut i: usize| {
        while !text.is_char_boundary(i) {
            i -= 1;
        }
        i
    };
    let from = edge(state.cursor.saturating_sub(AROUND / 2).min(text.len() - AROUND));
    let to = edge((from + AROUND).min(text.len()));
    let within = |i: usize| i.clamp(from, to) - from;
    (&text[from..to], within(state.cursor), within(state.anchor))
}

impl Dispatch<ZwpTextInputV3, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwpTextInputV3,
        event: zwp_text_input_v3::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwp_text_input_v3::Event as E;
        let Some(seat) = state.platform.seat() else { return };
        let t = &seat.text;
        match event {
            E::Enter { surface } => {
                t.entered.set(Of::surface(&surface));
                t.told.take();
            }
            E::Leave { .. } => {
                // The compositor forgets what it knew. The window drops what was being composed.
                t.heard.take();
                if t.composing.get() {
                    t.done(&state.platform);
                }
                t.sync_off();
            }
            E::PreeditString { text, cursor_begin, .. } => {
                let caret = usize::try_from(cursor_begin).ok();
                t.heard.borrow_mut().preedit = text.map(|t| (t, caret));
            }
            E::CommitString { text } => t.heard.borrow_mut().commit = text,
            E::DeleteSurroundingText { before_length, after_length } => {
                t.heard.borrow_mut().delete = (before_length as usize, after_length as usize);
            }
            E::Done { .. } => t.done(&state.platform),
            _ => {}
        }
    }
}

impl TextInput {
    fn sync_off(&self) {
        self.entered.set(None);
        if self.told.take().is_some()
            && let Some(wl) = &self.wl
        {
            wl.disable();
            wl.commit();
        }
    }
}

delegate_noop!(State: ignore ZwpTextInputManagerV3);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_is_cut_around_the_caret() {
        let text = "é".repeat(5000);
        let state = ImeState { caret: Default::default(), hints: 0, text, cursor: 5000, anchor: 0, composing: false };
        let (part, cursor, anchor) = around(&state);
        assert!(part.len() <= AROUND && part.chars().all(|c| c == 'é'));
        assert_eq!((cursor, anchor), (2000, 0));
        let end = ImeState { cursor: 10_000, ..state };
        let (part, cursor, _) = around(&end);
        assert_eq!((part.len(), cursor), (4000, 4000));
    }

    #[test]
    fn hints_say_what_a_field_is_for() {
        assert_eq!(content(hints::HIDDEN).1, ContentPurpose::Password);
        assert_eq!(content(hints::DIGITS).1, ContentPurpose::Digits);
        assert_eq!(content(0), (ContentHint::Completion | ContentHint::Spellcheck, ContentPurpose::Normal));
        assert!(!content(hints::HIDDEN).0.contains(ContentHint::Completion));
    }
}
