//! Where in a document its mistakes are. A unit only keeps where a binding starts, so that the rest of the place is
//! looked up in the source, once there is something to tell.

use dux_qml::Word;
use dux_qml::unit::{Binding, Bound, Pos};

use super::Doc;
use crate::coerce;
use crate::error::Error;
use crate::types::{ObjTy, PropTy, Slot, Ty, Type};

/// What a binding looks like in the source.
#[derive(Clone, Copy)]
struct Written {
    /// Of its own part of a dotted path.
    name: Pos,
    value: Pos,
}

impl Doc {
    fn written(&self, b: &Binding<Word>) -> Written {
        let start = b.pos;
        let found = self.engine().ok().and_then(|e| written(&e.document_text(&self.0.url)?, start, &b.name));
        found.unwrap_or(Written { name: start, value: start })
    }

    /// A mistake in the name of a binding.
    pub(super) fn misnamed(&self, message: String, b: &Binding<Word>) -> Error {
        Error::new(message).at(&self.0.url, self.written(b).name)
    }

    /// A mistake in what a binding gives.
    pub(super) fn misgiven(&self, message: String, b: &Binding<Word>) -> Error {
        Error::new(message).at(&self.0.url, self.written(b).value)
    }

    /// A literal that a property doesn't take.
    pub(super) fn mistyped(&self, t: &Type, slot: Slot, ty: &PropTy, enumeration: bool, b: &Binding<Word>) -> Error {
        let given = matches!(b.value, Bound::Bool(_) | Bound::Number(_) | Bound::String(_) | Bound::Null);
        let message = match (ty, self.engine()) {
            (PropTy::ListOf(_) | PropTy::Native(Ty::List(_) | Ty::Seq(_)), _) if given => {
                "Cannot assign primitives to lists".into()
            }
            _ if enumeration => "Invalid property assignment: unknown enumeration".into(),
            (PropTy::Object(_) | PropTy::Native(Ty::Object(_) | Ty::Component), Ok(engine)) => {
                let wanted = coerce::type_name(&engine, &t.props[slot].ty);
                format!("Invalid property assignment: unsupported type \"{wanted}\"")
            }
            _ => format!("Invalid property assignment: {} expected", coerce::expected(ty)),
        };
        self.misgiven(message, b)
    }

    /// An object that a property doesn't take.
    pub(super) fn misplaced(&self, t: &Type, slot: Slot, ty: &PropTy, given: &Type, b: &Binding<Word>) -> Error {
        let name = t.props[slot].name;
        let Ok(engine) = self.engine() else {
            return self.misgiven(format!("Cannot assign object to property \"{name}\""), b);
        };
        let class = given.printed(&engine);
        match ty {
            PropTy::ListOf(_) | PropTy::Native(Ty::List(_)) => {
                let wanted = coerce::item_name(&engine, ty);
                let m = format!(
                    "Cannot assign object of type \"{class}\" to list property \"{name}\"; expected \"{wanted}\""
                );
                self.misgiven(m, b)
            }
            PropTy::Object(ObjTy::Class(_) | ObjTy::Qml(_)) | PropTy::Native(Ty::Object(_)) => {
                let m = format!(
                    "Cannot assign object of type \"{}\" to property of type \"{}\" as the former is neither the same as the \
                     latter nor a sub-class of it.",
                    given.name,
                    coerce::type_name(&engine, ty)
                );
                self.misgiven(m, b)
            }
            PropTy::Native(Ty::String) => {
                self.misgiven("Cannot assign to property of unknown type \"QString\".".into(), b)
            }
            _ => {
                let wanted = coerce::type_name(&engine, ty);
                let m = format!(
                    "Cannot assign value of type \"{}\" to property \"{name}\", expecting \"{wanted}\"",
                    given.name
                );
                Error::new(m).at(&self.0.url, b.pos)
            }
        }
    }
}

fn written(source: &str, start: Pos, wanted: &str) -> Option<Written> {
    let line = source.split('\n').nth(start.line.checked_sub(1)? as usize)?;
    let mut units = 1;
    let skipped = line.char_indices().find(|(_, c)| {
        let here = units >= start.column;
        units += c.len_utf16() as u32;
        here
    })?;
    let offset = line.as_ptr() as usize - source.as_ptr() as usize + skipped.0;
    let mut cursor = Cursor { rest: source.get(offset..)?, pos: start };
    let mut name = start;
    loop {
        let (at, before) = (cursor.pos, cursor.rest);
        cursor.take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '$'));
        if before.strip_suffix(cursor.rest) == Some(wanted) {
            name = at;
        }
        cursor.skip_space();
        if !cursor.eat('.') {
            break;
        }
        cursor.skip_space();
    }
    if cursor.eat(':') {
        cursor.skip_space();
        return Some(Written { name, value: cursor.pos });
    }
    Some(Written { name, value: start })
}

struct Cursor<'a> {
    rest: &'a str,
    pos: Pos,
}

impl Cursor<'_> {
    fn eat(&mut self, c: char) -> bool {
        let there = self.rest.starts_with(c);
        if there {
            self.advance(c.len_utf8());
        }
        there
    }

    fn advance(&mut self, bytes: usize) {
        let (done, rest) = self.rest.split_at(bytes);
        for c in done.chars() {
            if c == '\n' {
                self.pos = Pos { line: self.pos.line + 1, column: 1 };
            } else {
                self.pos.column += c.len_utf16() as u32;
            }
        }
        self.rest = rest;
    }

    fn take_while(&mut self, wanted: impl Fn(char) -> bool) {
        self.advance(self.rest.find(|c| !wanted(c)).unwrap_or(self.rest.len()));
    }

    fn skip_space(&mut self) {
        loop {
            self.take_while(char::is_whitespace);
            let end = if self.rest.starts_with("//") {
                self.rest.find('\n')
            } else if self.rest.starts_with("/*") {
                self.rest.find("*/").map(|i| i + 2)
            } else {
                return;
            };
            self.advance(end.unwrap_or(self.rest.len()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_values_are_found() {
        let source = "Item {\n  \u{1F600} anchors . /* a: b */ fill\n  : // c\n   5\n  font { size: 1 } }";
        let at = |line, column, name| {
            let w = written(source, Pos { line, column }, name).unwrap();
            ((w.name.line, w.name.column), (w.value.line, w.value.column))
        };
        assert_eq!(at(2, 6, "fill"), ((2, 27), (4, 4)));
        assert_eq!(at(5, 10, "size"), ((5, 10), (5, 16)));
        assert_eq!(at(5, 3, "font"), ((5, 3), (5, 3)));
    }
}
