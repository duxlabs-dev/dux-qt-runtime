//! `TextEdit`: text of many lines, plain or with formats.

use std::rc::Rc;

use dux_engine::{Error, Native, Obj, Slot, Value, class};
use dux_scene::{CursorShape, Point};

use crate::edit::How;
use crate::field::{self, FIELD, field as f, publish, read, state};
use crate::text_document::{TEXT_DOCUMENT, TEXT_SELECTION};
use crate::{rich_field, scene};

class! {
    pub TEXT_EDIT "TextEdit": FIELD, mod text_edit {
        state: |_| Rc::new(Document);
        props {
            LINE_COUNT "lineCount": Ty::Int, flag::READONLY => Def::Num(1.0);
            PAINTED_WIDTH "paintedWidth": Ty::Real, flag::READONLY;
            PAINTED_HEIGHT "paintedHeight": Ty::Real, flag::READONLY;
            FORMAT "textFormat": Ty::Enum("TextFormat");
            MARGIN "textMargin": Ty::Real;
            BY_KEYBOARD "selectByKeyboard": Ty::Bool => Def::Bool(true);
            BASE_URL "baseUrl": Ty::Url, flag::RESET;
            HOVERED_LINK "hoveredLink": Ty::String, flag::READONLY;
            TAB_STOP "tabStopDistance": Ty::Real => Def::Num(80.0);
            TEXT_DOCUMENT "textDocument": Ty::Group(&TEXT_DOCUMENT), flag::READONLY | flag::CONSTANT | flag::FINAL;
            CURSOR_SELECTION "cursorSelection": Ty::Group(&TEXT_SELECTION), flag::READONLY | flag::CONSTANT | flag::FINAL;
        }
        signals {
            LINK_ACTIVATED "linkActivated"("link");
            LINK_HOVERED "linkHovered"("link");
        }
        methods {
            "positionAt(double,double)" => field::position_at;
            "append(QString)" => |o, a| {
                let Some(text) = a.first().map(Value::text) else { return Ok(Value::Undefined) };
                if rich_field::is_rich(o) {
                    rich_field::append(o, &text);
                    publish(o, false);
                    return Ok(Value::Undefined);
                }
                let len = read(o, |e| e.text().len());
                let text = if len == 0 { text.to_string() } else { format!("\n{text}") };
                field::replace(o, len..len, &text, How::Single, true);
                publish(o, false);
                Ok(Value::Undefined)
            };
            "linkAt(double,double)" => |o, a| match a {
                [x, y, ..] => {
                    let link = rich_field::link_at(o, Point::new(x.number(), y.number()));
                    Ok(link.unwrap_or_default().into())
                }
                _ => Err(Error::new("Insufficient arguments")),
            };
            "getFormattedText(int,int)" => |o, a| Ok(rich_field::formatted(o, field::range(o, a)).into());
        }
        enums {
            "TextFormat" { PlainText = 0, RichText = 1, AutoText = 2, MarkdownText = 3 }
            "Justify" { AlignJustify = 8 }
        }
    }
}

const ARROW: CursorShape = CursorShape(0);
const I_BEAM: CursorShape = CursorShape(4);
const HAND: CursorShape = CursorShape(13);

/// The mouse has another shape over a link, and where it doesn't select.
pub(crate) fn set_cursor(o: &Obj, on_link: bool) {
    let shape = match on_link {
        true => HAND,
        false if o.flag(f::BY_MOUSE) => I_BEAM,
        false => ARROW,
    };
    scene::set_cursor(o, Some(shape));
}

struct Document;

impl Native for Document {
    fn begin(&self, o: &Obj) {
        scene::set_cursor(o, Some(I_BEAM));
        if let Some(c) = o.ctx() {
            o.set_quiet(text_edit::BASE_URL, Value::Url(c.doc().url().clone()));
        }
    }

    fn filter(&self, o: &Obj, slot: Slot, value: Value) -> Option<Value> {
        if slot == text_edit::BY_KEYBOARD {
            state(o).by_keyboard.set(true);
        }
        Some(value)
    }

    fn reset(&self, o: &Obj, slot: Slot) -> bool {
        if slot != text_edit::BASE_URL {
            return false;
        }
        if let Some(c) = o.ctx() {
            o.set(slot, Value::Url(c.doc().url().clone()));
        }
        true
    }

    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        match slot {
            text_edit::MARGIN | text_edit::TAB_STOP => publish(o, false),
            text_edit::FORMAT => rich_field::set_format(o),
            f::BY_MOUSE => set_cursor(o, !o.string(text_edit::HOVERED_LINK).is_empty()),
            _ => {}
        }
    }
}

pub(crate) fn register(e: &dux_engine::Engine) {
    e.register("QtQuick", &[], &[("TextEdit", &TEXT_EDIT)]);
}
