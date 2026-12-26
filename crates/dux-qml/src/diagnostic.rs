use std::cell::{Cell, RefCell};
use std::fmt;

use crate::unit::{Name, Pos};

/// What is wrong with a document, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub url: Name,
    pub pos: Pos,
    pub message: String,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}:{}: {}", self.url, self.pos.line, self.pos.column, self.message)
    }
}

impl std::error::Error for Diagnostic {}

/// An error at a byte offset, before its line is known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Error {
    pub at: u32,
    pub message: String,
}

impl Error {
    pub fn new(at: u32, message: impl Into<String>) -> Self {
        Self { at, message: message.into() }
    }
}

/// Turns byte offsets into lines and columns. Columns count UTF-16 units, as Qt's do.
///
/// It reads no further than asked: the imports of a document are at its start.
pub(crate) struct Lines<'s> {
    text: &'s str,
    /// Where the lines start, of what was read.
    starts: RefCell<Vec<u32>>,
    read: Cell<usize>,
}

impl<'s> Lines<'s> {
    pub fn new(text: &'s str) -> Self {
        Self { text, starts: RefCell::new(vec![0]), read: Cell::new(0) }
    }

    pub fn pos(&self, at: u32) -> Pos {
        let at = at.min(self.text.len() as u32);
        let (bytes, mut starts) = (self.text.as_bytes(), self.starts.borrow_mut());
        for i in self.read.get()..at as usize {
            if bytes[i] == b'\n' || (bytes[i] == b'\r' && bytes.get(i + 1) != Some(&b'\n')) {
                starts.push(i as u32 + 1);
            }
        }
        self.read.set(self.read.get().max(at as usize));
        let line = starts.partition_point(|&s| s <= at) - 1;
        let start = starts[line];
        let column = if bytes[start as usize..at as usize].is_ascii() {
            at - start
        } else {
            let end = (0..4).map(|b| at as usize - b).find(|&e| self.text.is_char_boundary(e)).unwrap_or(0);
            self.text.get(start as usize..end).map_or(0, |t| t.chars().map(char::len_utf16).sum::<usize>()) as u32
        };
        Pos { line: line as u32 + 1, column: column + 1 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_in_any_order() {
        let lines = Lines::new("a\nb\r\né😀c\rd\n");
        let at = |i| {
            let p = lines.pos(i);
            (p.line, p.column)
        };
        assert_eq!([at(3), at(4), at(0)], [(2, 2), (2, 3), (1, 1)]);
        assert_eq!([at(11), at(12), at(13), at(14), at(99)], [(3, 4), (3, 5), (4, 1), (4, 2), (5, 1)]);
        assert_eq!([at(5), at(7), at(2)], [(3, 1), (3, 2), (2, 1)]);
    }
}
