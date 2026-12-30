// Ported from dux-qt-runtime's textdecorations.cpp (LGPL-3.0-only).
use super::*;
use dux_engine::coerce::number;
use dux_quick::{
    edit, field,
    text_document::{
        self,
        lines::{self, Delta, Run, Style},
    },
};
use std::collections::BTreeSet;
use std::ops::Range;

class! {
    pub(super) DECORATIONS "TextDecorations", mod marks {
        qt: "qs::widgets::TextDecorations";
        state: |_| Rc::new(Decorations::default());
        props {
            DOCUMENT "document": Ty::Object("TextDocument");
            PALETTE "palette": Ty::Var;
            SPELL "spellColor": Ty::Color;
            MATCH "matchColor": Ty::Color;
        }
        signals {
            CONTENTS "contentsChanged"("position", "removed", "added");
        }
        methods {
            "setLine" => |o, a| Ok(set_line(o, a).into());
            "clear" => |o, _| {
                if let Some(d) = o.obj(DOCUMENT) {
                    lines::clear(&d);
                }
                Ok(Value::Undefined)
            };
            "text" => |o, a| {
                let Some(e) = editor(o) else { return Ok(Value::str("")) };
                Ok(field::read(&e, |t| Value::str(&t.text()[range(t, a)])))
            };
            "replace" => |o, a| {
                if let Some(e) = editor(o) {
                    let at = field::read(&e, |t| range(t, a));
                    text_document::replace(&e, at, &arg(a, 2).text());
                }
                Ok(Value::Undefined)
            };
            "undoSteps" => |o, _| {
                Ok(editor(o).map_or(0, |e| field::read(&e, edit::Editor::undo_steps)).into())
            };
        }
    }
}
use marks::*;

fn editor(o: &Obj) -> Option<Obj> {
    o.obj(DOCUMENT)?.parent().filter(|p| p.is_class(&dux_quick::text_edit::TEXT_EDIT))
}

fn range(t: &edit::Editor, a: &[Value]) -> Range<usize> {
    let at = |i| t.from_utf16(number(a, i) as usize).unwrap_or(t.text().len());
    let start = at(0);
    start..at(1).max(start)
}

#[derive(Default)]
struct Decorations(RefCell<Vec<Style>>);

impl Native for Decorations {
    fn changed(&self, o: &Obj, slot: Slot, old: &Value) {
        match slot {
            DOCUMENT => {
                if let Some(d) = old.as_object() {
                    lines::unobserve(&d, o)
                }
                if let Some(d) = o.obj(DOCUMENT) {
                    lines::observe(&d, o, edited)
                }
            }
            PALETTE => {
                let roles = values(o, &o.get(PALETTE))
                    .iter()
                    .map(|v| {
                        let Value::Js(r) = v else { return Style::default() };
                        let get = |name| o.engine().js().get(r, name);
                        Style {
                            color: get("color").as_color(),
                            bold: get("bold").truthy(),
                            italic: get("italic").truthy(),
                            ..Default::default()
                        }
                    })
                    .collect();
                self.0.replace(roles);
            }
            _ => {}
        }
    }
}

fn edited(o: &Obj, delta: Option<Delta>) {
    if let Some(d) = delta {
        o.emit(CONTENTS, &[d.position.into(), d.removed.into(), d.added.into()]);
    }
}

fn set_line(o: &Obj, a: &[Value]) -> bool {
    let Some(doc) = o.obj(DOCUMENT) else { return false };
    let index = number(a, 0) as i32;
    if index < 0 {
        return false;
    }
    let [syntax, spell, found] = [1, 2, 3].map(|i| values(o, &arg(a, i)));
    let spelling = Style { spelling: o.get(SPELL).as_color(), ..Default::default() };
    let background = Style { background: o.get(MATCH).as_color(), ..Default::default() };
    let roles = o.state::<Decorations>().unwrap().0.borrow();
    let mut spans = Vec::new();
    let mut add = |pair: &[Value], style: Style| {
        let start = pair[0].number() as i32;
        let end = start.saturating_add(pair[1].number() as i32);
        if end > start.max(0) && style != Style::default() {
            spans.push((start.max(0) as usize..end as usize, style));
        }
    };
    for triple in syntax.as_chunks::<3>().0 {
        if let Some(&style) = roles.get(triple[2].number() as i32 as usize) {
            add(triple, style)
        }
    }
    for pair in spell.as_chunks::<2>().0 {
        add(pair, spelling)
    }
    for pair in found.as_chunks::<2>().0 {
        add(pair, background)
    }
    lines::set_line(&doc, index as usize, |text| merge(text, &spans))
}

// TextRequest needs disjoint byte ranges. Walk the UTF-16 endpoints in order so
// long highlighted lines need only one pass through the text.
fn merge(text: &str, spans: &[(Range<usize>, Style)]) -> Vec<Run> {
    let mut events = Vec::with_capacity(spans.len() * 2);
    for (i, (range, _)) in spans.iter().enumerate() {
        events.push((range.start, true, i));
        events.push((range.end, false, i));
    }
    events.sort_unstable();
    let mut active = BTreeSet::<usize>::new();
    let (mut byte, mut units) = (0, 0);
    let mut runs = Vec::new();
    for (to, enter, index) in events {
        let start = byte;
        while units < to && byte < text.len() {
            let c = text[byte..].chars().next().unwrap();
            byte += c.len_utf8();
            units += c.len_utf16();
        }
        if start < byte && !active.is_empty() {
            let mut style = Style::default();
            for &i in &active {
                let s = spans[i].1;
                style.bold |= s.bold;
                style.italic |= s.italic;
                style.color = s.color.or(style.color);
                style.background = s.background.or(style.background);
                style.spelling = s.spelling.or(style.spelling);
            }
            runs.push(Run { range: start..byte, style });
        }
        if enter {
            active.insert(index);
        } else {
            active.remove(&index);
        }
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::qml;

    #[test]
    fn replacements_are_single_utf16_edits() {
        let root = qml(r#"import Quickshell.Widgets
Item {
    property string changes
    TextEdit { id: edit; textFormat: TextEdit.PlainText; text: "a😀b\nx" }
    TextDecorations {
        id: d
        document: edit.textDocument
        onContentsChanged: (pos, removed, added) => {
            changes += [pos, removed, added, d.undoSteps(), d.text(pos, pos + added), edit.length].join() + ";"
        }
    }
    Component.onCompleted: {
        changes = ""
        d.replace(1, 3, "X")
        edit.undo()
        edit.redo()
        d.replace(-5, 1, "")
        d.replace(100, 200, "!")
        d.replace(1, -1, "y")
    }
}"#);
        assert_eq!(
            &*root.get_named("changes").unwrap().text(),
            "1,2,1,1,X,5;1,1,2,0,😀,6;1,2,1,1,X,5;0,1,0,2,,4;4,0,1,3,!,5;1,0,1,4,y,6;"
        );
    }

    #[test]
    fn switching_documents_preserves_raw_text_and_disconnects_the_old_editor() {
        let root = qml(r#"import Quickshell.Widgets
Item {
    property string mirror
    TextEdit { id: first; textFormat: TextEdit.PlainText }
    TextEdit { id: second; textFormat: TextEdit.PlainText }
    TextDecorations {
        id: d
        document: first.textDocument
        onContentsChanged: (at, removed, added) => {
            mirror = mirror.slice(0, at) + d.text(at, at + added) + mirror.slice(at + removed)
        }
    }
    Component.onCompleted: {
        d.document = second.textDocument
        first.insert(0, "old")
        d.replace(0, 0, "a\u00a0b\u2028c\nd")
        second.insert(1, "🍎")
        second.remove(1,3)
        d.document = null
        d.replace(0, 2, "detached")
        second.clear()
    }
}"#);
        assert_eq!(&*root.get_named("mirror").unwrap().text(), "a\u{a0}b\u{2028}c\nd");
    }

    #[test]
    fn formats_move_with_their_paragraph_without_editing_it() {
        let root = qml(r##"import Quickshell.Widgets
Item {
    property string result
    property var doc: edit.textDocument
    TextEdit { id: edit; text: "a\nx😀z"; textFormat: TextEdit.PlainText }
    TextDecorations {
        id: d
        document: edit.textDocument
        palette: [{}, {color: "#ff0000", bold: true}]
        matchColor: "#ffff00"
        spellColor: "#00ff00"
    }
    Component.onCompleted: {
        const apply = () => d.setLine(1, [0,4,1], [1,2], [1,3])
        result = [apply(), apply(), d.setLine(-1, [], [], []), d.undoSteps(), d.text(3,5)].join()
        edit.insert(0, "new\n")
    }
}"##);
        assert_eq!(&*root.get_named("result").unwrap().text(), "true,false,false,0,😀");
        let doc = root.get_named("doc").unwrap().as_object().unwrap();
        lines::with_runs(&doc, |l| {
            assert!(l.runs(1).is_empty());
            let r = l.runs(2);
            assert_eq!(r.len(), 3);
            assert_eq!(r[1].range, 1..5);
            assert!(r[1].style.bold && r[1].style.spelling.is_some() && r[1].style.background.is_some());
            assert_eq!(r[1].style.color.unwrap().r, 1.);
        })
        .unwrap();
        lines::clear(&doc);
        assert_eq!(lines::with_runs(&doc, |l| l.runs(2).len()), Some(0));
    }
}
