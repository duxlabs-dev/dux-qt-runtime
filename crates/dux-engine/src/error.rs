//! Errors as QML code sees them, with the place they came from.

use std::fmt;
use std::ops::{Deref, DerefMut};
use std::rc::Rc;

/// One word, as nearly everything can fail and hardly anything does: a result is moved by what it holds then.
#[derive(Clone, PartialEq)]
pub struct Error(Box<Report>);

#[derive(Clone, PartialEq)]
pub struct Report {
    pub message: String,
    pub url: Option<Rc<str>>,
    pub line: u32,
    pub column: u32,
    pub stack: Option<String>,
    /// Printed without a colon after its place, as Qt does with some.
    pub tight: bool,
    /// The log category Qt has for it, if not that of every other warning.
    pub category: Option<&'static str>,
    /// The JavaScript value that was thrown, for code further up that catches it.
    pub thrown: Option<crate::js::JsRef>,
    /// What else is wrong. Told apart as warnings, and as lines of one text otherwise.
    pub next: Option<Error>,
}

impl Deref for Error {
    type Target = Report;

    fn deref(&self) -> &Report {
        &self.0
    }
}

impl DerefMut for Error {
    fn deref_mut(&mut self) -> &mut Report {
        &mut self.0
    }
}

impl Error {
    #[cold]
    pub fn new(message: impl Into<String>) -> Self {
        Self::from(Report {
            message: message.into(),
            url: None,
            line: 0,
            column: 0,
            stack: None,
            tight: false,
            category: None,
            thrown: None,
            next: None,
        })
    }

    /// Joins two errors into one report.
    #[must_use]
    pub fn and(mut self, o: Self) -> Self {
        let mut last = &mut self.next;
        while let Some(e) = last {
            last = &mut e.next;
        }
        *last = Some(o);
        self
    }

    /// Places an error that has no place yet.
    pub fn at(mut self, url: &Rc<str>, pos: dux_qml::unit::Pos) -> Self {
        if self.url.is_none() {
            self.url = Some(url.clone());
            self.line = pos.line;
            self.column = pos.column;
        }
        self
    }
}

impl fmt::Debug for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(url) = &self.url {
            // Each document from a string has a number of its own, which nobody gave it.
            let numbered = url.rsplit_once('#').filter(|(_, n)| n.bytes().all(|b| b.is_ascii_digit()));
            f.write_str(numbered.map_or(&**url, |(url, _)| url))?;
            if self.line > 0 {
                write!(f, ":{}", self.line)?;
            }
            if self.column > 0 {
                write!(f, ":{}", self.column)?;
            }
            f.write_str(if self.tight { " " } else { ": " })?;
        }
        f.write_str(&self.message)?;
        match &self.next {
            Some(next) => write!(f, "\n{next}"),
            None => Ok(()),
        }
    }
}

impl std::error::Error for Error {}

impl From<dux_qml::Diagnostic> for Error {
    fn from(d: dux_qml::Diagnostic) -> Self {
        let mut e = Self::new(d.message);
        (e.url, e.line, e.column) = (Some(Rc::from(&*d.url)), d.pos.line, d.pos.column);
        e
    }
}

impl From<Report> for Error {
    fn from(r: Report) -> Self {
        Self(Box::new(r))
    }
}

impl From<String> for Error {
    fn from(s: String) -> Self {
        Self::new(s)
    }
}

impl From<&str> for Error {
    fn from(s: &str) -> Self {
        Self::new(s)
    }
}
