//! Tokens of QML and of the JavaScript in it.
//!
//! JavaScript is only tokenised far enough to find where a script ends; oxc parses it. Whether a `/` starts a regular
//! expression depends on what comes before it, so the caller says.

use crate::diagnostic::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tok {
    /// A name, contextual keywords such as `property` included.
    Ident,
    Keyword(Kw),
    Number,
    String,
    Template,
    Regex,
    LBrace,
    RBrace,
    LParen,
    RParen,
    LBracket,
    RBracket,
    Semi,
    Comma,
    Colon,
    Dot,
    OptionalDot,
    Question,
    Arrow,
    /// `++`, `--`.
    Update,
    /// `!`, `~`.
    Prefix,
    /// `+`, `-`.
    Sign,
    Star,
    Lt,
    Gt,
    Assign,
    /// Any other operator between two operands.
    Binary,
    Ellipsis,
    At,
    /// `#name`.
    Private,
    /// Skipped, never handed out.
    Illegal,
    Eof,
}

/// JavaScript's reserved words, by what they mean to the end of an expression.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kw {
    /// `true`, `null`, `this`, `super`: an operand.
    Operand,
    /// `typeof`, `new`, `delete`, `void`: before an operand.
    Unary,
    /// `in`, `instanceof`.
    Binary,
    Function,
    Class,
    If,
    Else,
    For,
    While,
    Do,
    Switch,
    Try,
    Catch,
    Finally,
    With,
    Return,
    Throw,
    Break,
    Continue,
    Var,
    Import,
    Default,
    Enum,
    Other,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Token {
    pub kind: Tok,
    pub start: u32,
    pub end: u32,
    /// A line break comes before it.
    pub newline: bool,
}

pub(crate) struct Lexer<'s> {
    pub src: &'s str,
    pub pos: usize,
    /// How many templates are around.
    templates: u32,
    /// Line breaks inside string literals, which QML allows and JavaScript doesn't.
    pub string_breaks: Vec<u32>,
    pub errors: Vec<Error>,
}

pub(crate) const TOO_DEEP: &str = "Maximum statement or expression depth exceeded";
/// Of templates within each other, which are read by recursion.
const MAX_TEMPLATES: u32 = 100;

fn keyword(word: &str) -> Option<Kw> {
    if !(2..=10).contains(&word.len()) || !word.as_bytes()[0].is_ascii_lowercase() {
        return None;
    }
    Some(match word {
        "true" | "false" | "null" | "this" | "super" => Kw::Operand,
        "typeof" | "new" | "delete" | "void" => Kw::Unary,
        "in" | "instanceof" => Kw::Binary,
        "function" => Kw::Function,
        "class" => Kw::Class,
        "if" => Kw::If,
        "else" => Kw::Else,
        "for" => Kw::For,
        "while" => Kw::While,
        "do" => Kw::Do,
        "switch" => Kw::Switch,
        "try" => Kw::Try,
        "catch" => Kw::Catch,
        "finally" => Kw::Finally,
        "with" => Kw::With,
        "return" => Kw::Return,
        "throw" => Kw::Throw,
        "break" => Kw::Break,
        "continue" => Kw::Continue,
        "var" | "const" => Kw::Var,
        "import" => Kw::Import,
        "default" => Kw::Default,
        "enum" => Kw::Enum,
        "case" | "debugger" | "export" | "extends" => Kw::Other,
        _ => return None,
    })
}

pub(crate) fn is_ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_' || c == '$' || (!c.is_ascii() && c.is_alphabetic())
}

pub(crate) fn is_ident_part(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || c == '_'
        || c == '$'
        || (!c.is_ascii() && (c.is_alphanumeric() || matches!(c, '\u{200c}' | '\u{200d}' | '\u{300}'..='\u{36f}')))
}

impl<'s> Lexer<'s> {
    pub fn new(src: &'s str) -> Self {
        // A byte order mark is no character of the document.
        let pos = if src.starts_with('\u{feff}') { 3 } else { 0 };
        Self { src, pos, templates: 0, string_breaks: Vec::new(), errors: Vec::new() }
    }

    pub fn text(&self, t: Token) -> &'s str {
        &self.src[t.start as usize..t.end as usize]
    }

    fn byte(&self, at: usize) -> u8 {
        self.src.as_bytes().get(at).copied().unwrap_or(0)
    }

    fn char(&self) -> Option<char> {
        self.src[self.pos..].chars().next()
    }

    fn error(&mut self, at: usize, message: &str) {
        self.errors.push(Error::new(at as u32, message));
    }

    /// Skips spaces and comments. True when there was a line break among them.
    fn trivia(&mut self) -> bool {
        let mut newline = false;
        loop {
            match self.byte(self.pos) {
                b'\n' | b'\r' => {
                    newline = true;
                    self.pos += 1;
                }
                b' ' | b'\t' | 0x0b | 0x0c => self.pos += 1,
                b'/' if self.byte(self.pos + 1) == b'/' => {
                    let rest = &self.src.as_bytes()[self.pos..];
                    self.pos += rest.iter().position(|&b| b == b'\n' || b == b'\r').unwrap_or(rest.len());
                }
                b'/' if self.byte(self.pos + 1) == b'*' => {
                    let body = self.pos + 2;
                    let len = self.src[body..].find("*/");
                    if len.is_none() {
                        self.error(self.pos, "Unclosed comment at end of file");
                    }
                    let end = len.map_or(self.src.len(), |l| body + l + 2);
                    // A comment over several lines ends a line, as in JavaScript.
                    newline |= self.src.as_bytes()[body..end].contains(&b'\n');
                    self.pos = end;
                }
                0x80.. => match self.char() {
                    Some('\u{2028}' | '\u{2029}') => {
                        newline = true;
                        self.pos += 3;
                    }
                    Some(c) if c.is_whitespace() || c == '\u{feff}' => self.pos += c.len_utf8(),
                    _ => return newline,
                },
                _ => return newline,
            }
        }
    }

    pub fn next(&mut self, regex: bool) -> Token {
        let newline = self.trivia();
        let start = self.pos;
        let mut kind = self.token(regex);
        if kind == Tok::Illegal {
            self.error(start, "Illegal character");
        }
        while kind == Tok::Illegal {
            self.trivia();
            kind = self.token(regex);
        }
        Token { kind, start: start as u32, end: self.pos as u32, newline }
    }

    fn token(&mut self, regex: bool) -> Tok {
        let start = self.pos;
        if start >= self.src.len() {
            return Tok::Eof;
        }
        let b = self.byte(start);
        let (b1, b2, b3) = (self.byte(start + 1), self.byte(start + 2), self.byte(start + 3));
        let (kind, len) = match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'_' | b'$' | b'\\' | 0x80.. => return self.word(),
            b'0'..=b'9' => return self.number(),
            b'.' if b1.is_ascii_digit() => return self.number(),
            b'"' | b'\'' => return self.string(b),
            b'`' => return self.template(),
            b'{' => (Tok::LBrace, 1),
            b'}' => (Tok::RBrace, 1),
            b'(' => (Tok::LParen, 1),
            b')' => (Tok::RParen, 1),
            b'[' => (Tok::LBracket, 1),
            b']' => (Tok::RBracket, 1),
            b';' => (Tok::Semi, 1),
            b',' => (Tok::Comma, 1),
            b':' => (Tok::Colon, 1),
            b'.' if b1 == b'.' && b2 == b'.' => (Tok::Ellipsis, 3),
            b'.' => (Tok::Dot, 1),
            b'?' => match (b1, b2) {
                (b'?', b'=') => (Tok::Assign, 3),
                (b'?', _) => (Tok::Binary, 2),
                (b'.', d) if !d.is_ascii_digit() => (Tok::OptionalDot, 2),
                _ => (Tok::Question, 1),
            },
            b'=' => match (b1, b2) {
                (b'=', b'=') => (Tok::Binary, 3),
                (b'=', _) => (Tok::Binary, 2),
                (b'>', _) => (Tok::Arrow, 2),
                _ => (Tok::Assign, 1),
            },
            b'!' => match (b1, b2) {
                (b'=', b'=') => (Tok::Binary, 3),
                (b'=', _) => (Tok::Binary, 2),
                _ => (Tok::Prefix, 1),
            },
            b'~' => (Tok::Prefix, 1),
            b'+' | b'-' if b1 == b => (Tok::Update, 2),
            b'+' | b'-' if b1 == b'=' => (Tok::Assign, 2),
            b'+' | b'-' => (Tok::Sign, 1),
            b'/' if regex => return self.regex(),
            b'*' => match (b1, b2) {
                (b'*', b'=') => (Tok::Assign, 3),
                (b'*', _) => (Tok::Binary, 2),
                (b'=', _) => (Tok::Assign, 2),
                _ => (Tok::Star, 1),
            },
            b'/' | b'%' | b'^' => match b1 {
                b'=' => (Tok::Assign, 2),
                _ => (Tok::Binary, 1),
            },
            b'&' | b'|' => match (b1 == b, b1, b2) {
                (true, _, b'=') => (Tok::Assign, 3),
                (true, ..) => (Tok::Binary, 2),
                (_, b'=', _) => (Tok::Assign, 2),
                _ => (Tok::Binary, 1),
            },
            b'<' => match (b1, b2) {
                (b'<', b'=') => (Tok::Assign, 3),
                (b'<', _) | (b'=', _) => (Tok::Binary, 2),
                _ => (Tok::Lt, 1),
            },
            b'>' => match (b1, b2, b3) {
                (b'>', b'>', b'=') => (Tok::Assign, 4),
                (b'>', b'>', _) => (Tok::Binary, 3),
                (b'>', b'=', _) => (Tok::Assign, 3),
                (b'>', ..) | (b'=', ..) => (Tok::Binary, 2),
                _ => (Tok::Gt, 1),
            },
            b'@' => (Tok::At, 1),
            b'#' => {
                self.pos += 1;
                if self.char().is_some_and(is_ident_start) {
                    self.word();
                } else {
                    self.error(start, "Illegal character");
                }
                return Tok::Private;
            }
            _ => {
                self.pos += 1;
                return Tok::Illegal;
            }
        };
        self.pos = start + len;
        kind
    }

    fn word(&mut self) -> Tok {
        let start = self.pos;
        let mut escaped = false;
        loop {
            let b = self.byte(self.pos);
            if b.is_ascii_alphanumeric() || b == b'_' || b == b'$' {
                self.pos += 1;
            } else if b == b'\\' && self.byte(self.pos + 1) == b'u' {
                escaped = true;
                self.pos += 2;
                if self.byte(self.pos) == b'{' {
                    while !matches!(self.byte(self.pos), 0 | b'}') {
                        self.pos += 1;
                    }
                    self.pos = (self.pos + 1).min(self.src.len());
                }
            } else if b >= 0x80 {
                match self.char() {
                    Some(c) if is_ident_part(c) => self.pos += c.len_utf8(),
                    _ => break,
                }
            } else {
                break;
            }
        }
        if self.pos == start {
            self.pos += self.char().map_or(1, char::len_utf8);
            return Tok::Illegal;
        }
        if escaped {
            return Tok::Ident;
        }
        keyword(&self.src[start..self.pos]).map_or(Tok::Ident, Tok::Keyword)
    }

    fn number(&mut self) -> Tok {
        let radix = self.byte(self.pos) == b'0' && matches!(self.byte(self.pos + 1) | 0x20, b'x' | b'b' | b'o');
        let mut dot = false;
        while self.pos < self.src.len() {
            let b = self.byte(self.pos);
            let exponent = !radix && matches!(b, b'e' | b'E') && matches!(self.byte(self.pos + 1), b'+' | b'-');
            if exponent {
                self.pos += 2;
            } else if b == b'.' && !radix && !dot {
                dot = true;
                self.pos += 1;
            } else if b.is_ascii_alphanumeric() || b == b'_' {
                self.pos += 1;
            } else {
                break;
            }
        }
        Tok::Number
    }

    fn string(&mut self, quote: u8) -> Tok {
        let start = self.pos;
        self.pos += 1;
        loop {
            if self.pos >= self.src.len() {
                self.error(start, "Unclosed string at end of file");
                return Tok::String;
            }
            match self.byte(self.pos) {
                b'\\' => {
                    self.pos += 1;
                    self.pos += if self.src[self.pos..].starts_with("\r\n") {
                        2
                    } else {
                        self.char().map_or(0, char::len_utf8)
                    };
                }
                b'\n' => {
                    self.string_breaks.push(self.pos as u32);
                    self.pos += 1;
                }
                b if b == quote => {
                    self.pos += 1;
                    return Tok::String;
                }
                _ => self.pos += 1,
            }
        }
    }

    fn template(&mut self) -> Tok {
        let start = self.pos;
        self.pos += 1;
        loop {
            match self.byte(self.pos) {
                _ if self.pos >= self.src.len() => {
                    self.error(start, "Unclosed template string at end of file");
                    return Tok::Template;
                }
                b'\\' => {
                    self.pos += 1;
                    self.pos += self.char().map_or(0, char::len_utf8);
                }
                b'`' => {
                    self.pos += 1;
                    return Tok::Template;
                }
                b'$' if self.byte(self.pos + 1) == b'{' => {
                    self.pos += 2;
                    if self.templates == MAX_TEMPLATES {
                        self.error(start, TOO_DEEP);
                        self.pos = self.src.len();
                        return Tok::Template;
                    }
                    self.templates += 1;
                    self.balanced(Tok::LBrace, false);
                    self.templates -= 1;
                }
                _ => self.pos += 1,
            }
        }
    }

    fn regex(&mut self) -> Tok {
        let start = self.pos;
        let mut class = false;
        self.pos += 1;
        loop {
            match self.byte(self.pos) {
                b'\n' | b'\r' | 0 => {
                    self.error(start, "Unterminated regular expression literal");
                    return Tok::Regex;
                }
                b'\\' => {
                    self.pos += 1;
                    self.pos += self.char().map_or(0, char::len_utf8);
                    continue;
                }
                b'[' => class = true,
                b']' => class = false,
                b'/' if !class => break,
                _ => {}
            }
            self.pos += 1;
        }
        self.pos += 1;
        while self.byte(self.pos).is_ascii_alphanumeric() {
            self.pos += 1;
        }
        Tok::Regex
    }

    /// Skips to after the bracket that closes `open`, which was just read. `block` is whether a `{` starts statements
    /// and not an object. Returns false when brackets don't match, after reporting it.
    pub fn balanced(&mut self, open: Tok, block: bool) -> bool {
        struct Open {
            kind: Tok,
            /// What a `/` after the closing bracket is.
            regex_after: bool,
        }
        const MAX_DEPTH: usize = 1000;
        let mut stack = vec![Open { kind: open, regex_after: block }];
        let mut prev = open;
        let mut regex = true;
        loop {
            let t = self.next(regex);
            let mut after = true;
            match t.kind {
                Tok::LParen => {
                    let condition = matches!(prev, Tok::Keyword(Kw::If | Kw::While | Kw::For | Kw::With));
                    stack.push(Open { kind: t.kind, regex_after: condition });
                }
                Tok::LBracket => stack.push(Open { kind: t.kind, regex_after: false }),
                Tok::LBrace => {
                    let object = matches!(
                        prev,
                        Tok::Assign
                            | Tok::Binary
                            | Tok::Comma
                            | Tok::LParen
                            | Tok::LBracket
                            | Tok::Question
                            | Tok::Colon
                            | Tok::Sign
                            | Tok::Prefix
                            | Tok::Keyword(Kw::Return | Kw::Unary | Kw::Binary)
                    );
                    stack.push(Open { kind: t.kind, regex_after: !object });
                }
                Tok::RParen | Tok::RBracket | Tok::RBrace => {
                    let top = stack.last().expect("not empty");
                    let wanted = match top.kind {
                        Tok::LParen => (Tok::RParen, "Expected token `)'"),
                        Tok::LBracket => (Tok::RBracket, "Expected token `]'"),
                        _ => (Tok::RBrace, "Expected token `}'"),
                    };
                    if t.kind != wanted.0 {
                        self.error(t.start as usize, wanted.1);
                        self.pos = t.start as usize;
                        return false;
                    }
                    after = top.regex_after;
                    stack.pop();
                    if stack.is_empty() {
                        return true;
                    }
                }
                Tok::Ident | Tok::Number | Tok::String | Tok::Template | Tok::Regex | Tok::Private | Tok::Update => {
                    after = false;
                }
                Tok::Keyword(k) => {
                    // `a.if / 2`: after a dot it's a name.
                    after = !matches!(k, Kw::Operand) && !matches!(prev, Tok::Dot | Tok::OptionalDot);
                }
                Tok::Eof => {
                    let message = match stack.last().map(|o| o.kind) {
                        Some(Tok::LParen) => "Expected token `)'",
                        Some(Tok::LBracket) => "Expected token `]'",
                        _ => "Expected token `}'",
                    };
                    self.error(t.start as usize, message);
                    return false;
                }
                _ => {}
            }
            if stack.len() > MAX_DEPTH {
                self.error(t.start as usize, TOO_DEEP);
                self.pos = self.src.len();
                return false;
            }
            prev = t.kind;
            regex = after;
        }
    }
}
