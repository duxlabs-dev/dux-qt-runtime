//! Long strings that go back and forth between native values and the VM.
//!
//! Each side has strings of its own, so one that crosses is copied. A loop over a long text, whether all of it runs in
//! the VM or only half, hands the same text over each time round: only the first times copy it.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use psychoscript::{HostCtx, Val};

use crate::js::JsRef;

/// Shorter ones are as quick to copy as to find.
pub(crate) const LONG: usize = 256;
/// From this on a copy costs more than keeping the VM's string does.
const BIG: usize = 16 << 10;
const KEPT: usize = 8;
/// In bytes, for all that are kept. The newest is kept whatever its size: code may be going through it.
const MOST: usize = 8 << 20;
const SEEN: usize = 8;

struct Text {
    text: Rc<str>,
    /// Once somebody asked.
    is_ascii: Cell<Option<bool>>,
    /// The VM's string of the same text, which can't end or change while this holds it.
    js: Option<JsRef>,
}

/// The last few, until the turn ends.
#[derive(Default)]
pub(crate) struct Texts {
    kept: RefCell<VecDeque<Text>>,
    seen: RefCell<Seen>,
}

/// Smaller texts that went to the VM once. Held, or another could take the place of one in memory and pass for it.
#[derive(Default)]
struct Seen {
    texts: [Option<Rc<str>>; SEEN],
    next: usize,
}

impl Texts {
    pub fn clear(&self) {
        drop(self.kept.take());
        drop(self.seen.take());
    }

    pub fn is_ascii(&self, text: &Rc<str>) -> bool {
        if text.len() < LONG {
            return text.is_ascii();
        }
        if let Some(known) = self.kept.borrow().iter().find(|t| Rc::ptr_eq(&t.text, text)) {
            let is_ascii = known.is_ascii.get().unwrap_or_else(|| text.is_ascii());
            known.is_ascii.set(Some(is_ascii));
            return is_ascii;
        }
        let is_ascii = text.is_ascii();
        self.add(text, Some(is_ascii), None);
        is_ascii
    }

    pub fn js<'a>(&self, ctx: &HostCtx<'a>, text: &Rc<str>) -> Option<Val<'a>> {
        self.kept.borrow().iter().find(|t| Rc::ptr_eq(&t.text, text))?.js.as_ref()?.get(ctx)
    }

    /// Whether to keep the VM's string of a text that goes there now. Most go once, and to keep one costs more than to
    /// copy a few hundred bytes, so a smaller one has to come a second time.
    pub fn is_worth_keeping(&self, text: &Rc<str>) -> bool {
        if text.len() >= BIG {
            return true;
        }
        let mut seen = self.seen.borrow_mut();
        if seen.texts.iter().flatten().any(|t| Rc::ptr_eq(t, text)) {
            return true;
        }
        let i = seen.next;
        seen.texts[i] = Some(text.clone());
        seen.next = (i + 1) % SEEN;
        false
    }

    /// The text of the VM's string `v`, which has `len` bytes.
    pub fn of_js<'a>(&self, ctx: &HostCtx<'a>, v: Val<'a>, len: usize) -> Option<Rc<str>> {
        let texts = self.kept.borrow();
        // One the VM adds to in place is the same string and longer.
        let is = |t: &&Text| {
            t.text.len() == len
                && t.js.as_ref().and_then(|r| r.get(ctx)).is_some_and(|known| ctx.is_same_string(known, v))
        };
        texts.iter().find(is).map(|t| t.text.clone())
    }

    pub fn pair(&self, text: &Rc<str>, js: JsRef) {
        let mut js = Some(js);
        if let Some(known) = self.kept.borrow_mut().iter_mut().find(|t| Rc::ptr_eq(&t.text, text)) {
            js = known.js.replace(js.take().expect("just made"));
        } else {
            self.add(text, None, js.take());
        }
        // Only now, with nothing borrowed.
        drop(js);
    }

    fn add(&self, text: &Rc<str>, is_ascii: Option<bool>, js: Option<JsRef>) {
        let mut oldest = smallvec::SmallVec::<[Text; 1]>::new();
        let mut texts = self.kept.borrow_mut();
        let mut bytes = text.len() + texts.iter().map(|t| t.text.len()).sum::<usize>();
        while (texts.len() == KEPT || bytes > MOST)
            && let Some(t) = texts.pop_front()
        {
            bytes -= t.text.len();
            oldest.push(t);
        }
        texts.push_back(Text { text: text.clone(), is_ascii: Cell::new(is_ascii), js });
        drop(texts);
        drop(oldest);
    }
}
