//! `section` of a `ListView`: a label where a run of rows with the same value begins.

use std::cell::Cell;
use std::rc::Rc;

use dux_engine::builtin::{self, QT_OBJECT};
use dux_engine::{Native, Obj, Slot, Value, class};

use crate::item::{self, is_item, set_parent_item};
use crate::views::list::{is_list, list_view};
use crate::views::place::Shape;
use crate::views::scroll::{self, content};
use crate::views::view::{self, Shown, State, attached};

class! {
    pub VIEW_SECTION "ViewSection": QT_OBJECT, mod view_section {
        state: |_| Rc::new(Section);
        props {
            PROPERTY "property": Ty::String;
            CRITERIA "criteria": Ty::Enum("SectionCriteria");
            DELEGATE "delegate": Ty::Component;
            LABELS "labelPositioning": Ty::Int => Def::Num(1.0);
        }
        signals {
            // Qt declares it and never gives it.
            SECTIONS_CHANGED "sectionsChanged";
        }
        enums {
            "SectionCriteria" { FullString = 0, FirstCharacter = 1 }
            "LabelPositioning" { InlineLabels = 1, CurrentLabelAtStart = 2, NextLabelAtEnd = 4 }
        }
    }
}

class! {
    /// The name a label's delegate gets.
    LABEL "QQuickViewSectionLabel": QT_OBJECT, mod label {
        kind: Kind::Abstract("");
        props { SECTION "section": Ty::String; }
    }
}

const INLINE: u32 = 1;
const AT_START: u32 = 2;
const AT_END: u32 = 4;

struct Section;

impl Native for Section {
    fn changed(&self, g: &Obj, slot: Slot, _: &Value) {
        if let Some(o) = g.parent().filter(|o| is_list(o) && o.is_complete()) {
            view::state(&o).sections_changed(&o, slot == view_section::DELEGATE);
        }
    }
}

/// A label, with what tells it its section.
pub struct Label {
    pub item: Obj,
    names: Obj,
    hidden: Cell<bool>,
}

impl Label {
    fn is(&self, section: &str) -> bool {
        *self.names.string(label::SECTION) == *section
    }

    fn set(&self, section: &str) {
        self.names.set(label::SECTION, Value::str(section));
    }

    /// Leaves it out of the drawing.
    pub fn hide(&self, on: bool) {
        if self.hidden.replace(on) != on {
            item::hide(&self.item, on);
        }
    }

    pub fn end(&self) {
        set_parent_item(&self.item, None);
        self.item.retire();
    }
}

/// How many labels wait to be used again.
const SPARE: usize = 5;

/// The labels that stay at the view's ends.
#[derive(Default)]
pub struct Pinned {
    spare: Vec<Rc<Label>>,
    current: Option<Rc<Label>>,
    next: Option<Rc<Label>>,
}

pub fn group(o: &Obj) -> Option<Obj> {
    if !is_list(o) || !o.has_group(list_view::SECTION) {
        return None;
    }
    o.group(list_view::SECTION).filter(|g| !g.string(view_section::PROPERTY).is_empty())
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

impl State {
    /// The section of a row.
    fn section_at(&self, g: &Obj, index: usize) -> Rc<str> {
        let all = self.source().value(index, &g.string(view_section::PROPERTY)).text();
        if g.num(view_section::CRITERIA) == 1.0 {
            all.chars().next().map_or("".into(), |c| c.to_string().into())
        } else {
            all
        }
    }

    /// Tells an item its section, and gives it a label where one begins.
    pub fn update_section(&self, o: &Obj, s: &Shown) {
        let Some(g) = group(o) else {
            self.drop_label(s);
            return;
        };
        let Some(i) = s.index.get() else { return };
        let count = self.source().count();
        let own = self.section_at(&g, i);
        let before = if i > 0 { self.section_at(&g, i - 1) } else { "".into() };
        let after = if i + 1 < count { self.section_at(&g, i + 1) } else { "".into() };
        let a = attached(o, &s.item);
        a.set_together(&[
            (view::attached::PREVIOUS, Value::String(before.clone())),
            (view::attached::SECTION, Value::String(own.clone())),
            (view::attached::NEXT, Value::String(after)),
        ]);
        let labels = g.num(view_section::LABELS) as u32;
        // A label that stays at the start leaves the first row its own.
        let wanted = !same(&before, &own) && (labels & INLINE != 0 || (i == 0 && labels & AT_START != 0));
        if !wanted {
            self.drop_label(s);
            return;
        }
        let known = s.label.borrow().clone();
        match known {
            Some(l) => l.set(&own),
            None => *s.label.borrow_mut() = self.make_label(o, &g, &own),
        }
    }

    pub fn drop_label(&self, s: &Shown) {
        let Some(l) = s.label.take() else { return };
        if self.pinned.borrow().spare.len() == SPARE || l.item.is_destroyed() {
            l.end();
            return;
        }
        l.hide(true);
        self.pinned.borrow_mut().spare.push(l);
    }

    fn make_label(&self, o: &Obj, g: &Obj, section: &str) -> Option<Rc<Label>> {
        let c = g.obj(view_section::DELEGATE)?;
        while let Some(l) = { self.pinned.borrow_mut().spare.pop() } {
            if !l.item.is_destroyed() {
                l.hide(false);
                l.set(section);
                return Some(l);
            }
        }
        let names = Obj::of(o.engine(), &LABEL);
        names.set_quiet(label::SECTION, Value::str(section));
        names.mark_complete();
        let made = builtin::make(&c, Some(&names), |i| {
            i.set_parent(Some(o));
            if is_item(i) {
                if i.num(item::item::Z) == 0.0 {
                    i.set(item::item::Z, 2.0);
                }
                set_parent_item(i, Some(&content(o)));
            }
        });
        match made {
            Ok(item) if is_item(&item) => {
                item.own(names.clone());
                Some(Rc::new(Label { item, names, hidden: Cell::new(false) }))
            }
            Ok(item) => {
                item.destroy();
                None
            }
            Err(e) => {
                o.engine().warn(&e);
                None
            }
        }
    }

    fn sections_changed(&self, o: &Obj, others: bool) {
        self.unpin();
        let all = self.shown();
        all.iter().for_each(|s| self.drop_label(s));
        if others {
            self.forget_labels();
        }
        all.iter().for_each(|s| self.update_section(o, s));
        self.relayout(o);
        self.follow_sections(o);
    }

    pub fn unpin(&self) {
        let l = {
            let mut p = self.pinned.borrow_mut();
            [p.current.take(), p.next.take()]
        };
        l.into_iter().flatten().for_each(|l| l.end());
    }

    /// Ends the labels that wait to be used again.
    pub fn forget_labels(&self) {
        let all = std::mem::take(&mut self.pinned.borrow_mut().spare);
        all.iter().for_each(|l| l.end());
    }

    /// The view scrolled, or its rows changed.
    pub fn follow_sections(&self, o: &Obj) {
        let all = self.shown();
        let Some(g) = group(o) else {
            if is_list(o) {
                o.set(list_view::CURRENT_SECTION, Value::str(""));
            }
            return;
        };
        let sh = Shape::of(o);
        let (from, size) = (self.position(o, &sh), scroll::viewport(o, sh.axis));
        let labels = g.num(view_section::LABELS) as u32;
        let first = all.iter().find(|s| s.end(&sh) > from).or(all.last());
        let current = first.and_then(|s| s.index.get()).map_or("".into(), |i| self.section_at(&g, i));
        let next =
            all.iter().filter(|s| s.start_of_item(&sh) >= from + size).find_map(|s| s.index.get()).or_else(|| {
                all.last().and_then(|s| s.index.get()).map(|i| i + 1).filter(|i| *i < self.source().count())
            });
        let next = if labels & AT_END != 0 { next.map_or("".into(), |i| self.section_at(&g, i)) } else { "".into() };
        o.set(list_view::CURRENT_SECTION, Value::String(current.clone()));
        if labels & (AT_START | AT_END) == 0 {
            return;
        }
        // Labels in the way of one that stays hide, or push it.
        let (mut top, mut bottom) = (None, None);
        for s in &all {
            let Some(l) = s.label.borrow().clone() else { continue };
            let (at, len) = (s.pos.get(), sh.size(&l.item));
            let below = labels & AT_START == 0 || at >= from;
            let above = labels & AT_END == 0 || at + len < from + size;
            l.hide(!(below && above));
            if below && top.is_none() {
                top = Some(at);
            }
            if at + len < from + size {
                bottom = Some(at + len);
            }
        }
        if labels & AT_START != 0 {
            let l = self.pin(o, &g, true, &current);
            if let Some(l) = l {
                let len = sh.size(&l.item);
                let begun = from > self.start(&sh);
                l.item.set(item::item::VISIBLE, begun && !current.is_empty());
                let at = top.map_or(from, |t| from.min(t - len));
                self.put_part(&sh, &l.item, at, len);
            }
        }
        if labels & AT_END != 0 {
            let l = self.pin(o, &g, false, &next);
            if let Some(l) = l {
                let len = sh.size(&l.item);
                l.item.set(item::item::VISIBLE, !next.is_empty() && !same(&next, &current));
                let at = from + size - len;
                self.put_part(&sh, &l.item, bottom.map_or(at, |b| at.max(b)), len);
            }
        }
    }

    fn pin(&self, o: &Obj, g: &Obj, start: bool, section: &str) -> Option<Rc<Label>> {
        let known = {
            let p = self.pinned.borrow();
            if start { p.current.clone() } else { p.next.clone() }
        };
        if let Some(l) = known {
            if !l.is(section) {
                l.set(section);
            }
            return Some(l);
        }
        let l = self.make_label(o, g, section)?;
        let mut p = self.pinned.borrow_mut();
        *(if start { &mut p.current } else { &mut p.next }) = Some(l.clone());
        Some(l)
    }
}

#[test]
fn a_section_created_outside_a_list_has_no_view_to_notify() {
    // Qt 6.12.1 crashes here. A missing view must not bring down the runtime.
    let root = crate::fixture::create(
        r#"import QtQuick
Item {
    property int value
    Component { id: factory; ViewSection {} }
    Component.onCompleted: {
        let section = factory.createObject(this)
        section.labelPositioning = 2
        value = section.labelPositioning
    }
}"#,
    );
    assert_eq!(root.get_named("value").unwrap().number(), 2.);
}
