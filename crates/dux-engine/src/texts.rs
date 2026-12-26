//! Long strings that go back and forth between compiled code and the VM.
//!
//! Each side has strings of its own, so one that crosses is copied. A loop over a long text, half of it done by the VM,
//! hands the same text over each time round: only the first time copies it.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use psychoscript::{HostCtx, Val};

use crate::js::JsRef;

/// Shorter ones are as quick to copy as to find.
pub(crate) const LONG: usize = 256;
const KEPT: usize = 4;

struct Text {
    text: Rc<str>,
    is_ascii: bool,
    /// The VM's string of the same text, which can't end or change while this holds it.
    js: Option<JsRef>,
}

/// The last few, until the turn ends.
#[derive(Default)]
pub(crate) struct Texts(RefCell<VecDeque<Text>>);

impl Texts {
    pub fn clear(&self) {
        drop(self.0.take());
    }

    pub fn is_ascii(&self, text: &Rc<str>) -> bool {
        if text.len() < LONG {
            return text.is_ascii();
        }
        if let Some(known) = self.0.borrow().iter().find(|t| Rc::ptr_eq(&t.text, text)) {
            return known.is_ascii;
        }
        let is_ascii = text.is_ascii();
        self.add(Text { text: text.clone(), is_ascii, js: None });
        is_ascii
    }

    pub fn js<'a>(&self, ctx: &HostCtx<'a>, text: &Rc<str>) -> Option<Val<'a>> {
        self.0.borrow().iter().find(|t| Rc::ptr_eq(&t.text, text))?.js.as_ref()?.get(ctx)
    }

    /// The text of the VM's string `v`, which has `len` bytes.
    pub fn of_js<'a>(&self, ctx: &HostCtx<'a>, v: Val<'a>, len: usize) -> Option<Rc<str>> {
        let texts = self.0.borrow();
        // One the VM adds to in place is the same string and longer.
        let is = |t: &&Text| {
            t.text.len() == len
                && t.js.as_ref().and_then(|r| r.get(ctx)).is_some_and(|known| ctx.is_same_string(known, v))
        };
        texts.iter().find(is).map(|t| t.text.clone())
    }

    pub fn pair(&self, text: &Rc<str>, js: JsRef) {
        let mut js = Some(js);
        if let Some(known) = self.0.borrow_mut().iter_mut().find(|t| Rc::ptr_eq(&t.text, text)) {
            js = known.js.replace(js.take().expect("just made"));
        } else {
            self.add(Text { text: text.clone(), is_ascii: text.is_ascii(), js: js.take() });
        }
        // Only now, with nothing borrowed.
        drop(js);
    }

    fn add(&self, text: Text) {
        let mut texts = self.0.borrow_mut();
        let oldest = if texts.len() == KEPT { texts.pop_front() } else { None };
        texts.push_back(text);
        drop(texts);
        drop(oldest);
    }
}
