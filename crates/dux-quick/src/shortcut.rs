//! `Shortcut`: keys that work whichever item has the focus.

use std::cell::RefCell;
use std::rc::Rc;

use dux_engine::{Engine, Native, Obj, Slot, Value, WeakObj, class};
use dux_scene::KeyEvent;

use crate::item::is_item;
use crate::key_sequence::{MODIFIERS, Sequence, meanings};
use crate::scene::{self, Scene, ShortcutRules};

const APPLICATION: f64 = 2.0;

class! {
    pub SHORTCUT "Shortcut": dux_engine::builtin::QT_OBJECT, mod shortcut {
        state: |_| Rc::new(State::default());
        props {
            SEQUENCE "sequence": Ty::Var, flag::FINAL;
            SEQUENCES "sequences": Ty::Array, flag::FINAL;
            NATIVE_TEXT "nativeText": Ty::String, flag::READONLY | flag::COMPUTED | flag::FINAL;
            PORTABLE_TEXT "portableText": Ty::String, flag::READONLY | flag::COMPUTED | flag::FINAL;
            ENABLED "enabled": Ty::Bool, flag::FINAL => Def::Bool(true);
            AUTO_REPEAT "autoRepeat": Ty::Bool, flag::FINAL => Def::Bool(true);
            CONTEXT "context": Ty::Enum("ShortcutContext"), flag::FINAL => Def::Num(1.0);
        }
        signals {
            ACTIVATED "activated";
            ACTIVATED_AMBIGUOUSLY "activatedAmbiguously";
        }
    }
}

class! {
    pub STANDARD_KEY "StandardKey": dux_engine::builtin::QT_OBJECT, mod standard_key {
        kind: Kind::Abstract("");
        enums {
            "SequenceFormat" { NativeText = 0, PortableText = 1 }
            "SequenceMatch" { NoMatch = 0, PartialMatch = 1, ExactMatch = 2 }
            "StandardKey" {
                UnknownKey = 0, HelpContents = 1, WhatsThis = 2, Open = 3, Close = 4, Save = 5, New = 6, Delete = 7,
                Cut = 8, Copy = 9, Paste = 10, Undo = 11, Redo = 12, Back = 13, Forward = 14, Refresh = 15,
                ZoomIn = 16, ZoomOut = 17, Print = 18, AddTab = 19, NextChild = 20, PreviousChild = 21, Find = 22,
                FindNext = 23, FindPrevious = 24, Replace = 25, SelectAll = 26, Bold = 27, Italic = 28,
                Underline = 29, MoveToNextChar = 30, MoveToPreviousChar = 31, MoveToNextWord = 32,
                MoveToPreviousWord = 33, MoveToNextLine = 34, MoveToPreviousLine = 35, MoveToNextPage = 36,
                MoveToPreviousPage = 37, MoveToStartOfLine = 38, MoveToEndOfLine = 39, MoveToStartOfBlock = 40,
                MoveToEndOfBlock = 41, MoveToStartOfDocument = 42, MoveToEndOfDocument = 43, SelectNextChar = 44,
                SelectPreviousChar = 45, SelectNextWord = 46, SelectPreviousWord = 47, SelectNextLine = 48,
                SelectPreviousLine = 49, SelectNextPage = 50, SelectPreviousPage = 51, SelectStartOfLine = 52,
                SelectEndOfLine = 53, SelectStartOfBlock = 54, SelectEndOfBlock = 55, SelectStartOfDocument = 56,
                SelectEndOfDocument = 57, DeleteStartOfWord = 58, DeleteEndOfWord = 59, DeleteEndOfLine = 60,
                InsertParagraphSeparator = 61, InsertLineSeparator = 62, SaveAs = 63, Preferences = 64, Quit = 65,
                FullScreen = 66, Deselect = 67, DeleteCompleteLine = 68, Backspace = 69, Cancel = 70,
            }
        }
    }
}

#[derive(Default)]
struct State {
    one: RefCell<Option<Sequence>>,
    many: RefCell<Vec<Sequence>>,
}

/// Of an engine.
#[derive(Default)]
struct Shortcuts {
    all: RefCell<Vec<WeakObj>>,
    /// The keys of a chord so far.
    typed: RefCell<Vec<u32>>,
    /// The last sequence several shortcuts have, and whose turn is next.
    turn: RefCell<(Sequence, usize)>,
}

impl State {
    fn sequences(&self) -> Vec<Sequence> {
        self.one.borrow().iter().chain(self.many.borrow().iter()).cloned().collect()
    }
}

impl Native for State {
    fn begin(&self, o: &Obj) {
        let known = o.engine().provided_or(Shortcuts::default);
        known.all.borrow_mut().push(o.downgrade());
    }

    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        match slot {
            shortcut::SEQUENCE => {
                let v = o.get(slot);
                let all = Sequence::of(&v, o.engine());
                if all.len() > 1 {
                    o.warn(&format!(
                        "Shortcut: Only binding to one of multiple key bindings associated with {}. Use 'sequences: [ \
                         <key> ]' to bind to all of them.",
                        v.text()
                    ));
                }
                *self.one.borrow_mut() = all.into_iter().next();
            }
            shortcut::SEQUENCES => {
                let Value::Array(all) = o.get(slot) else { return };
                *self.many.borrow_mut() = all.iter().flat_map(|v| Sequence::of(v, o.engine())).collect();
            }
            _ => return,
        }
        o.announce(shortcut::NATIVE_TEXT);
        o.announce(shortcut::PORTABLE_TEXT);
    }

    fn read(&self, _: &Obj, slot: Slot) -> Value {
        let first = self.sequences().into_iter().next().unwrap_or_default();
        Value::str(if slot == shortcut::NATIVE_TEXT { first.native() } else { first.portable() })
    }

    fn destroyed(&self, o: &Obj) {
        o.engine().provided_or(Shortcuts::default).all.borrow_mut().retain(|w| !w.is(o));
    }
}

fn applies(o: &Obj, s: &Scene) -> bool {
    if !o.flag(shortcut::ENABLED) {
        return false;
    }
    if o.num(shortcut::CONTEXT) == APPLICATION {
        return true;
    }
    let Some(own) = scene::around(o) else { return false };
    let Some(rules) = o.engine().provided::<ShortcutRules>() else { return own == *s };
    let heard = if (rules.in_families)(o.engine()) { own.is_active() } else { own == *s };
    heard && !is_silenced(o, &own, &rules)
}

fn is_silenced(o: &Obj, s: &Scene, rules: &ShortcutRules) -> bool {
    let around = std::iter::successors(o.parent(), Obj::parent).find(|p| is_item(p) || scene::owned_by(p).is_some());
    around.is_some_and(|p| match is_item(&p) {
        true => scene::of(&p).is_some() && (rules.silences)(s, &p),
        false => (rules.silences)(s, s.content()),
    })
}

pub(crate) fn forget(e: &Engine) {
    e.provided_or(Shortcuts::default).typed.take();
}

/// Whether a shortcut took the key, or waits for the next one of a chord.
pub(crate) fn deliver(s: &Scene, e: &KeyEvent) -> bool {
    let known = s.engine().provided_or(Shortcuts::default);
    // Keys that are held for others don't end a chord.
    if (0x0100_0020..=0x0100_0026).contains(&e.key) {
        return !known.typed.borrow().is_empty();
    }
    let before = known.typed.take();
    let all: Vec<(Obj, Sequence)> = known
        .all
        .borrow()
        .iter()
        .rev()
        .filter_map(WeakObj::upgrade)
        .filter_map(|o| Some((o.state::<State>()?.sequences(), o.clone())))
        .flat_map(|(seqs, o)| seqs.into_iter().map(move |s| (o.clone(), s)))
        .collect();
    for key in meanings(e) {
        let typed: Vec<u32> = before.iter().copied().chain([key]).collect();
        let fits: Vec<_> = all.iter().filter(|(o, q)| q.0.starts_with(&typed) && applies(o, s)).collect();
        if fits.is_empty() {
            continue;
        }
        let exact: Vec<&Obj> = fits.iter().filter(|(_, q)| q.0 == typed).map(|(o, _)| o).collect();
        if exact.is_empty() {
            *known.typed.borrow_mut() = typed;
            return true;
        }
        activate(&known, &exact, Sequence(typed), e.repeat);
        return true;
    }
    !before.is_empty()
}

fn activate(known: &Shortcuts, all: &[&Obj], sequence: Sequence, repeat: bool) {
    let turn = {
        let mut turn = known.turn.borrow_mut();
        let at = if turn.0 == sequence { turn.1 % all.len() } else { 0 };
        *turn = (sequence, at + 1);
        at
    };
    let o = all[turn];
    if repeat && !o.flag(shortcut::AUTO_REPEAT) {
        return;
    }
    o.emit(if all.len() > 1 { shortcut::ACTIVATED_AMBIGUOUSLY } else { shortcut::ACTIVATED }, &[]);
}

/// The first binding of what `Shortcut.sequence` takes: keys, each with its modifiers.
pub fn strokes(v: &Value, e: &Engine) -> Vec<(u32, u32)> {
    let first = Sequence::of(v, e).into_iter().next().unwrap_or_default();
    first.0.iter().map(|k| (k & !MODIFIERS, k & MODIFIERS)).collect()
}

pub(crate) fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("Shortcut", &SHORTCUT), ("StandardKey", &STANDARD_KEY)]);
}
