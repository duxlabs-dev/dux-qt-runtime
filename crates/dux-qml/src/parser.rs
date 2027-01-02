//! Parses documents. Scripts are only delimited here, with JavaScript's rules for where a statement without a semicolon
//! ends; [`crate::js`] parses them.
//!
//! What is an error follows Qt 6.8, except for a stray `;` between members, which Qt refuses in some places only.

use std::borrow::Cow;

use crate::ast::*;
use crate::diagnostic::Error;
use crate::lexer::{Kw, Lexer, Tok, Token};

type R<T> = Result<T, Error>;

const MAX_ERRORS: usize = 50;
const MAX_DEPTH: u32 = 256;

/// Position after the imports and before the root. Only used with the source it came from.
pub(crate) struct Start {
    token: Token,
    prev: u32,
}

pub(crate) struct Parser<'s> {
    lexer: Lexer<'s>,
    /// The token at hand. `lexer.pos` is after it.
    t: Token,
    /// Where the token before it ends.
    prev_end: u32,
    depth: u32,
    /// The last statement can't have a `;` any more: it ended with a block, or its own was read.
    closed: bool,
    errors: Vec<Error>,
}

/// Line breaks inside strings, which JavaScript doesn't have, as escapes. Lines and columns stay what they were.
pub(crate) fn escape_string_breaks(source: &str) -> Cow<'_, str> {
    // A string runs over a line only in documents that are rare: the lexer finds them while parsing.
    let mut parser = Parser::new(source);
    parser.document();
    let mut breaks = parser.lexer.string_breaks;
    if breaks.is_empty() {
        return Cow::Borrowed(source);
    }
    breaks.sort_unstable();
    breaks.dedup();
    let mut text = String::with_capacity(source.len() + breaks.len() * 3);
    let mut from = 0;
    for at in breaks {
        let end = at as usize - usize::from(source[..at as usize].ends_with('\r'));
        text.push_str(&source[from..end]);
        text.push_str("\\n\\");
        from = end;
    }
    text.push_str(&source[from..]);
    Cow::Owned(text)
}

impl<'s> Parser<'s> {
    pub fn new(src: &'s str) -> Self {
        let mut lexer = Lexer::new(src);
        let t = lexer.next(true);
        Self { lexer, t, prev_end: 0, depth: 0, closed: false, errors: Vec::new() }
    }

    /// The document, every error found in it by position, and whether a string runs over a line.
    pub fn parse(mut self) -> (Document<'s>, Vec<Error>, bool) {
        let document = self.document();
        self.finish(document)
    }

    pub fn start(&self) -> Option<Start> {
        (self.errors.is_empty() && self.lexer.errors.is_empty() && self.lexer.string_breaks.is_empty())
            .then_some(Start { token: self.t, prev: self.prev_end })
    }

    pub fn resume(src: &'s str, at: Start) -> (Document<'s>, Vec<Error>, bool) {
        let mut lexer = Lexer::new(src);
        lexer.pos = at.token.end as usize;
        let mut parser = Self { lexer, t: at.token, prev_end: at.prev, depth: 0, closed: false, errors: Vec::new() };
        let document = parser.body(Document::default());
        parser.finish(document)
    }

    fn finish(mut self, document: Document<'s>) -> (Document<'s>, Vec<Error>, bool) {
        let mut errors = self.errors;
        errors.append(&mut self.lexer.errors);
        errors.sort_by_key(|e| e.at);
        // One mistake often shows up twice at the same place.
        errors.dedup_by_key(|e| e.at);
        (document, errors, !self.lexer.string_breaks.is_empty())
    }

    fn bump(&mut self) -> Token {
        let t = self.t;
        self.prev_end = t.end;
        self.t = self.lexer.next(false);
        t
    }

    /// Reads the token at hand again as the start of a value, where `/` starts a regular expression.
    fn rescan(&mut self) {
        let newline = self.t.newline;
        if self.lexer.src.as_bytes().get(self.t.start as usize) == Some(&b'/') {
            self.lexer.pos = self.t.start as usize;
            self.t = Token { newline, ..self.lexer.next(true) };
        }
    }

    /// The token after the one at hand.
    fn peek(&mut self) -> Token {
        let (pos, errors, breaks) = (self.lexer.pos, self.lexer.errors.len(), self.lexer.string_breaks.len());
        let t = self.lexer.next(true);
        self.lexer.pos = pos;
        self.lexer.errors.truncate(errors);
        self.lexer.string_breaks.truncate(breaks);
        t
    }

    fn text(&self) -> &'s str {
        self.lexer.text(self.t)
    }

    fn is(&self, word: &str) -> bool {
        self.t.kind == Tok::Ident && self.text() == word
    }

    fn describe(&self) -> String {
        match self.t.kind {
            Tok::Ident => "identifier".into(),
            Tok::Number => "numeric literal".into(),
            Tok::String => "string literal".into(),
            Tok::Template => "template literal".into(),
            Tok::Regex => "regular expression".into(),
            _ => self.text().into(),
        }
    }

    fn unexpected<T>(&self) -> R<T> {
        Err(match self.t.kind {
            Tok::Eof => Error::new(self.t.start, "Unexpected end of file"),
            _ => Error::new(self.t.start, format!("Unexpected token `{}'", self.describe())),
        })
    }

    fn expected<T>(&self, what: &str) -> R<T> {
        Err(Error::new(self.t.start, format!("Expected token `{what}'")))
    }

    fn expect(&mut self, kind: Tok, what: &str) -> R<Token> {
        if self.t.kind == kind { Ok(self.bump()) } else { self.expected(what) }
    }

    /// A name of a declaration or in a path.
    fn ident(&mut self) -> R<Ident<'s>> {
        match self.t.kind {
            Tok::Ident => {
                let t = self.bump();
                Ok(Ident { text: self.lexer.text(t), at: t.start })
            }
            Tok::Keyword(_) => Err(Error::new(
                self.t.start,
                format!("ECMAScript keyword \"{}\" cannot be used as a QML identifier.", self.text()),
            )),
            _ => self.expected("identifier"),
        }
    }

    fn path(&mut self) -> R<Path<'s>> {
        let mut parts = Vec::with_capacity(1);
        parts.push(self.ident()?);
        while self.t.kind == Tok::Dot {
            self.bump();
            parts.push(self.ident()?);
        }
        Ok(Path { parts })
    }

    pub fn header(&mut self) -> Document<'s> {
        let mut document = Document::default();
        loop {
            let kind = self.t.kind;
            let result = match kind {
                Tok::Semi => {
                    self.bump();
                    Ok(())
                }
                Tok::Keyword(Kw::Import) => self.import().map(|i| document.imports.push(i)),
                Tok::Ident if self.is("pragma") && self.peek().kind == Tok::Ident => {
                    self.pragma().map(|p| document.pragmas.push(p))
                }
                _ => break,
            };
            if let Err(e) = result {
                self.errors.push(e);
                // The rest of its line.
                while !(self.t.newline || matches!(self.t.kind, Tok::Eof | Tok::Semi)) {
                    self.bump();
                }
            }
        }
        document
    }

    fn document(&mut self) -> Document<'s> {
        let header = self.header();
        self.body(header)
    }

    fn body(&mut self, mut document: Document<'s>) -> Document<'s> {
        let root = self.annotations().and_then(|()| match self.t.kind {
            Tok::Ident => {
                let ty = self.path()?;
                if !is_type(&ty) {
                    self.errors.push(Error::new(ty.at(), "Expected type name"));
                }
                self.object(ty)
            }
            _ => self.unexpected(),
        });
        match root {
            Ok(root) => {
                document.root = Some(root);
                if self.t.kind == Tok::Semi {
                    self.bump();
                }
                if self.t.kind != Tok::Eof {
                    let message = match self.t.kind {
                        Tok::RBrace => "Unexpected token `}'",
                        _ => "Syntax error",
                    };
                    self.errors.push(Error::new(self.t.start, message));
                }
            }
            Err(e) => self.errors.push(e),
        }
        document
    }

    fn end_of_line(&mut self) -> R<()> {
        match self.t.kind {
            Tok::Semi => {
                self.bump();
                Ok(())
            }
            Tok::Eof => Ok(()),
            _ if self.t.newline => Ok(()),
            _ => self.expected(";"),
        }
    }

    fn pragma(&mut self) -> R<Pragma<'s>> {
        self.bump();
        let name = self.ident()?;
        let mut values = Vec::new();
        if self.t.kind == Tok::Colon && !self.t.newline {
            loop {
                self.bump();
                values.push(match self.t.kind {
                    Tok::String => {
                        let t = self.bump();
                        Cow::Owned(unquote(self.lexer.text(t)))
                    }
                    _ => Cow::Borrowed(self.ident()?.text),
                });
                if self.t.kind != Tok::Comma {
                    break;
                }
            }
        }
        self.end_of_line()?;
        Ok(Pragma { name, values })
    }

    fn import(&mut self) -> R<Import<'s>> {
        let at = self.bump().start;
        let target_at = self.t.start;
        let target = if self.t.kind == Tok::String {
            let t = self.bump();
            Target::Path(unquote(self.lexer.text(t)))
        } else {
            Target::Module(join(&self.path()?))
        };
        let mut version = None;
        if self.t.kind == Tok::Number && !self.t.newline {
            let t = self.bump();
            let text = self.lexer.text(t);
            let (major, minor) = match text.split_once('.') {
                Some((major, minor)) => (major.parse(), minor.parse()),
                None => (text.parse(), Ok(crate::unit::ANY_MINOR)),
            };
            match (major, minor) {
                (Ok(major), Ok(minor)) => version = Some((major, minor)),
                _ => return Err(Error::new(t.start, "Expected token `version number'")),
            }
        }
        let mut alias = None;
        if self.is("as") && !self.t.newline {
            self.bump();
            let name = self.ident()?;
            if !name.text.starts_with(char::is_uppercase) {
                self.errors.push(Error::new(
                    name.at,
                    format!("Invalid import qualifier '{}': must start with an uppercase letter", name.text),
                ));
            }
            alias = Some(name);
        }
        self.end_of_line()?;
        Ok(Import { at, target, target_at, version, alias })
    }

    /// `@Name { ... }` before an object or a member. They only matter to tools.
    fn annotations(&mut self) -> R<()> {
        while self.t.kind == Tok::At {
            self.bump();
            let ty = self.path()?;
            self.object(ty)?;
        }
        Ok(())
    }

    /// An object from its `{` on.
    fn object(&mut self, ty: Path<'s>) -> R<Object<'s>> {
        self.expect(Tok::LBrace, "{")?;
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(self.give_up("Objects are nested too deep"));
        }
        let mut members = Vec::new();
        // How many `;` can follow the last member.
        let mut ends = 0;
        loop {
            match self.t.kind {
                Tok::RBrace => break,
                Tok::Eof => {
                    // The innermost object reports it; the ones around it would only repeat it.
                    self.errors.push(Error::new(self.t.start, "Expected token `}'"));
                    break;
                }
                Tok::Semi => {
                    if ends == 0 {
                        self.errors.push(Error::new(self.t.start, "Unexpected token `;'"));
                    }
                    ends = ends.max(1) - 1;
                    self.bump();
                    continue;
                }
                _ => {}
            }
            let start = self.t.start;
            match self.annotations().and_then(|()| self.member()) {
                Ok(member) => {
                    ends = self.ends(&member);
                    members.push(member);
                }
                Err(e) => {
                    ends = 1;
                    self.errors.push(e);
                    if self.errors.len() >= MAX_ERRORS {
                        self.give_up("");
                        break;
                    }
                    self.recover(start);
                }
            }
        }
        self.depth -= 1;
        if self.t.kind == Tok::RBrace {
            self.bump();
        }
        Ok(Object { ty, members })
    }

    /// How many `;` belong to a member that was just read: a statement's own, and one that a property can have after its
    /// value.
    fn ends(&self, member: &Member) -> u32 {
        let own = |v: &Value| u32::from(matches!(v, Value::Script(_)) && !self.closed);
        match member {
            Member::Binding { value, .. } => own(value),
            Member::Property(p) => 1 + p.value.as_ref().map_or(0, own),
            _ => 0,
        }
    }

    /// Goes to the end of the file, so that everything around returns.
    fn give_up(&mut self, message: &str) -> Error {
        let error = Error::new(self.t.start, message);
        self.lexer.pos = self.lexer.src.len();
        self.t = self.lexer.next(false);
        error
    }

    /// Skips to where the next member probably starts, after an error in the one at `start`: a name at the start of a
    /// line, or what follows a `;`, outside of the brackets the member opened.
    fn recover(&mut self, start: u32) {
        let failed = self.t.start;
        self.lexer.pos = start as usize;
        self.t = Token { newline: false, ..self.lexer.next(false) };
        let mut open = Vec::new();
        loop {
            let after = self.t.start > failed || (self.t.start == failed && failed > start);
            match self.t.kind {
                Tok::Eof => return,
                Tok::Semi if open.is_empty() && self.t.start >= failed => {
                    self.bump();
                    return;
                }
                Tok::Ident | Tok::Keyword(_) if open.is_empty() && after && self.t.newline => return,
                Tok::LBrace | Tok::LParen | Tok::LBracket => open.push(self.t.kind),
                // A brace closes whatever is open inside it.
                Tok::RBrace => match open.iter().rposition(|k| *k == Tok::LBrace) {
                    Some(at) => open.truncate(at),
                    None => return,
                },
                Tok::RParen if open.last() == Some(&Tok::LParen) => {
                    open.pop();
                }
                Tok::RBracket if open.last() == Some(&Tok::LBracket) => {
                    open.pop();
                }
                _ => {}
            }
            self.bump();
        }
    }

    fn member(&mut self) -> R<Member<'s>> {
        match self.t.kind {
            Tok::Keyword(Kw::Function) => return self.method(),
            Tok::Keyword(Kw::Enum) => return self.enumeration(),
            Tok::Keyword(Kw::Default) => return self.property(),
            Tok::Ident => {}
            _ => return self.unexpected(),
        }
        let next = self.peek().kind;
        // `signal: 5` and `property.x: 5` are bindings.
        if matches!(next, Tok::Ident | Tok::Keyword(_)) {
            match self.text() {
                "property" | "readonly" | "final" | "virtual" | "override" => return self.property(),
                "required" => {
                    let (pos, t, prev_end) = (self.lexer.pos, self.t, self.prev_end);
                    self.bump();
                    // `required property int a`, but `required property` names one called so.
                    let modifier = matches!(
                        self.text(),
                        "property" | "default" | "readonly" | "required" | "final" | "virtual" | "override"
                    ) && matches!(self.peek().kind, Tok::Ident | Tok::Keyword(_));
                    if modifier {
                        self.lexer.pos = pos;
                        (self.t, self.prev_end) = (t, prev_end);
                        return self.property();
                    }
                    let name = self.ident()?;
                    self.end_of_member()?;
                    return Ok(Member::Required(name));
                }
                "signal" => return self.signal(),
                "component" => return self.component(),
                _ => {}
            }
        }
        let name = self.path()?;
        match self.t.kind {
            Tok::Colon => {
                self.bump();
                let value = self.value()?;
                Ok(Member::Binding { name, value })
            }
            Tok::LBrace => {
                let object = self.object(name)?;
                Ok(Member::Object(object))
            }
            Tok::Ident if self.text() == "on" => {
                self.bump();
                let target = self.path()?;
                if self.t.kind != Tok::LBrace {
                    return self.expected("{");
                }
                let object = self.object(name)?;
                Ok(Member::On { object, target })
            }
            _ => self.expected(":"),
        }
    }

    fn end_of_member(&mut self) -> R<()> {
        match self.t.kind {
            Tok::RBrace => Ok(()),
            _ => self.end_of_line(),
        }
    }

    fn property(&mut self) -> R<Member<'s>> {
        let at = self.t.start;
        let mut modifiers = Modifiers::default();
        loop {
            let word = self.text();
            let flag = match word {
                "default" => &mut modifiers.default,
                "required" => &mut modifiers.required,
                "readonly" => &mut modifiers.readonly,
                "final" => &mut modifiers.is_final,
                "virtual" => &mut modifiers.is_virtual,
                "override" => &mut modifiers.is_override,
                "property" => break,
                _ => return self.expected("property"),
            };
            if std::mem::replace(flag, true) {
                return Err(Error::new(self.t.start, format!("Duplicated '{word}' attribute is not allowed.")));
            }
            self.bump();
        }
        self.bump();
        let ty = self.ty()?;
        let name = self.ident()?;
        let mut value = None;
        if self.t.kind == Tok::Colon {
            self.bump();
            value = Some(self.value()?);
            // Only a declaration needs a separator after its array of objects.
            if matches!(value, Some(Value::Array(_))) && self.t.kind != Tok::Semi {
                self.end_of_member()?;
            }
        } else if self.t.kind != Tok::Semi && self.t.kind != Tok::RBrace && !self.t.newline {
            return self.expected(":");
        }
        Ok(Member::Property(Property { at, modifiers, ty, name, value }))
    }

    /// `int`, `var`, `QtQuick.Item`, `list<Item>`.
    fn ty(&mut self) -> R<Type> {
        if self.t.kind == Tok::Keyword(Kw::Var) && self.text() == "var"
            || self.t.kind == Tok::Keyword(Kw::Unary) && self.text() == "void"
        {
            let t = self.bump();
            return Ok(Type { list: false, name: self.lexer.text(t).into() });
        }
        let path = self.path()?;
        if self.t.kind != Tok::Lt {
            return Ok(Type { list: false, name: join(&path) });
        }
        if path.parts.len() != 1 || path.parts[0].text != "list" {
            return Err(Error::new(path.at(), "Unexpected property type"));
        }
        self.bump();
        let element = self.ty()?;
        if element.list {
            return Err(Error::new(self.t.start, "Lists of lists are not supported"));
        }
        self.expect(Tok::Gt, ">")?;
        Ok(Type { list: true, name: element.name })
    }

    fn signal(&mut self) -> R<Member<'s>> {
        self.bump();
        let name = self.ident()?;
        let mut params = Vec::new();
        if self.t.kind == Tok::LParen && !self.t.newline {
            self.bump();
            while self.t.kind != Tok::RParen {
                params.push(self.signal_param()?);
                match self.t.kind {
                    Tok::Comma => {
                        self.bump();
                        if self.t.kind == Tok::RParen {
                            return self.expected("identifier");
                        }
                    }
                    Tok::RParen => {}
                    _ => return self.expected(")"),
                }
            }
            self.bump();
        }
        self.end_of_member()?;
        Ok(Member::Signal { name, params })
    }

    /// `int x` or `x: int`.
    fn signal_param(&mut self) -> R<Param<'s>> {
        if self.t.kind == Tok::Ident && self.peek().kind == Tok::Colon {
            let name = self.ident()?;
            self.bump();
            return Ok(Param { name, ty: Some(self.ty()?) });
        }
        let ty = self.ty()?;
        Ok(Param { ty: Some(ty), name: self.ident()? })
    }

    fn enumeration(&mut self) -> R<Member<'s>> {
        let at = self.bump().start;
        let name = self.ident()?;
        self.expect(Tok::LBrace, "{")?;
        let mut values = Vec::new();
        loop {
            let name = self.ident()?;
            let mut value = None;
            let mut at = name.at;
            if self.t.kind == Tok::Assign && self.text() == "=" {
                self.bump();
                let negative = self.t.kind == Tok::Sign && self.text() == "-";
                if negative {
                    self.bump();
                }
                at = self.t.start;
                let t = self.expect(Tok::Number, "numeric literal")?;
                let Some(number) = number(self.lexer.text(t)) else {
                    return Err(Error::new(t.start, "Enum value must be an integer"));
                };
                value = Some(if negative { -number } else { number });
            }
            values.push(EnumValue { name, value, at });
            match self.t.kind {
                Tok::Comma => self.bump(),
                Tok::RBrace => break,
                _ => return self.expected("}"),
            };
        }
        self.bump();
        Ok(Member::Enum { at, name, values })
    }

    fn component(&mut self) -> R<Member<'s>> {
        let at = self.bump().start;
        let name = self.ident()?;
        self.expect(Tok::Colon, ":")?;
        let ty = self.path()?;
        if !is_type(&ty) {
            return Err(Error::new(ty.at(), "Expected type name"));
        }
        let object = self.object(ty)?;
        Ok(Member::Component { at, name, object })
    }

    fn method(&mut self) -> R<Member<'s>> {
        let start = self.bump().start;
        if self.t.kind == Tok::Star {
            self.bump();
        }
        self.ident()?;
        self.signature_and_body()?;
        Ok(Member::Method(Script { kind: ScriptKind::Method, start, end: self.prev_end }))
    }

    fn signature_and_body(&mut self) -> R<()> {
        if self.t.kind != Tok::LParen {
            return self.expected("(");
        }
        self.brackets(false)?;
        if self.t.kind == Tok::Colon {
            self.bump();
            self.ty()?;
        }
        self.block()
    }

    /// What comes after the `:` of a binding.
    fn value(&mut self) -> R<Value<'s>> {
        self.rescan();
        match self.t.kind {
            Tok::Ident => {
                // An object, when a path is followed by `{`.
                let (pos, t, prev_end, errors) = (self.lexer.pos, self.t, self.prev_end, self.lexer.errors.len());
                if let Ok(path) = self.path()
                    && self.t.kind == Tok::LBrace
                {
                    if !is_type(&path) {
                        return Err(Error::new(path.at(), "Expected type name"));
                    }
                    return Ok(Value::Object(self.object(path)?));
                }
                self.lexer.pos = pos;
                self.lexer.errors.truncate(errors);
                (self.t, self.prev_end) = (t, prev_end);
            }
            Tok::LBracket => {
                if let Some(objects) = self.array()? {
                    return Ok(Value::Array(objects));
                }
            }
            _ => {}
        }
        let script = self.script()?;
        Ok(Value::Script(script))
    }

    /// `[Foo {}, Bar {}]`. Nothing, and nothing read, for an array of JavaScript.
    fn array(&mut self) -> R<Option<Vec<Object<'s>>>> {
        let (pos, t, prev_end, errors) = (self.lexer.pos, self.t, self.prev_end, self.lexer.errors.len());
        self.bump();
        let first = match self.t.kind {
            Tok::Ident => self.path().ok().filter(|p| self.t.kind == Tok::LBrace && is_type(p)),
            _ => None,
        };
        let Some(mut ty) = first else {
            self.lexer.pos = pos;
            self.lexer.errors.truncate(errors);
            (self.t, self.prev_end) = (t, prev_end);
            return Ok(None);
        };
        let mut objects = Vec::new();
        loop {
            objects.push(self.object(ty)?);
            if self.t.kind == Tok::Comma {
                self.bump();
            } else if self.t.kind != Tok::RBracket {
                return self.expected("]");
            }
            if self.t.kind == Tok::RBracket {
                break;
            }
            ty = self.path()?;
        }
        self.bump();
        Ok(Some(objects))
    }

    fn script(&mut self) -> R<Script> {
        let start = self.t.start;
        let kind = match self.t.kind {
            Tok::LBrace => {
                // `{ "a": 1 }` can only be an object.
                let object = matches!(self.peek().kind, Tok::String | Tok::Number) && {
                    let (pos, t) = (self.lexer.pos, self.t);
                    self.bump();
                    let colon = self.peek().kind == Tok::Colon;
                    self.lexer.pos = pos;
                    self.t = t;
                    colon
                };
                if object { ScriptKind::Expression } else { ScriptKind::Block }
            }
            Tok::Keyword(Kw::If | Kw::Switch | Kw::Try | Kw::With) | Tok::Semi => ScriptKind::Statement,
            Tok::Keyword(Kw::For | Kw::While | Kw::Do) => {
                return Err(Error::new(start, format!("Unexpected token `{}'", self.describe())));
            }
            _ => ScriptKind::Expression,
        };
        if kind == ScriptKind::Expression {
            self.expression()?;
            let end = self.prev_end;
            // A function, or an object that starts the value, ends by itself.
            self.closed = self.lexer.src.as_bytes()[end as usize - 1] != b'}';
            if self.closed {
                self.end_of_member()?;
            }
            return Ok(Script { kind, start, end });
        }
        self.statement()?;
        Ok(Script { kind, start, end: self.prev_end })
    }

    /// Skips from an opening bracket to after its match.
    fn brackets(&mut self, block: bool) -> R<()> {
        if !self.lexer.balanced(self.t.kind, block) {
            // The lexer has reported it and stands at the bracket that doesn't match.
            let error = self.lexer.errors.pop().expect("an error");
            self.t = self.lexer.next(false);
            return Err(error);
        }
        self.prev_end = self.lexer.pos as u32;
        self.t = self.lexer.next(false);
        Ok(())
    }

    /// Skips a statement. Its semicolon isn't part of it, except within a statement.
    fn statement(&mut self) -> R<()> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(self.give_up("Maximum statement or expression depth exceeded"));
        }
        self.closed = false;
        let result = self.statement_inner();
        self.depth -= 1;
        result
    }

    fn condition(&mut self) -> R<()> {
        self.bump();
        if self.t.kind != Tok::LParen {
            return self.expected("(");
        }
        self.brackets(false)
    }

    fn block(&mut self) -> R<()> {
        if self.t.kind != Tok::LBrace {
            return self.expected("{");
        }
        self.brackets(true)
    }

    /// One that ends its statement.
    fn last_block(&mut self) -> R<()> {
        self.block()?;
        self.closed = true;
        Ok(())
    }

    fn statement_inner(&mut self) -> R<()> {
        // A `/` after a statement's head starts a regular expression.
        self.rescan();
        let Tok::Keyword(kw) = self.t.kind else {
            return match self.t.kind {
                Tok::LBrace => self.last_block(),
                // It ends here, though the `;` is still to be read.
                Tok::Semi => {
                    self.prev_end = self.t.end;
                    Ok(())
                }
                _ => self.expression(),
            };
        };
        match kw {
            Kw::If => {
                self.condition()?;
                self.statement()?;
                if self.t.kind == Tok::Semi && self.peek().kind == Tok::Keyword(Kw::Else) {
                    self.bump();
                }
                if self.t.kind == Tok::Keyword(Kw::Else) {
                    self.bump();
                    self.statement()?;
                }
                Ok(())
            }
            Kw::While | Kw::With | Kw::For => {
                self.condition()?;
                self.statement()
            }
            Kw::Do => {
                self.bump();
                self.statement()?;
                if self.t.kind == Tok::Semi {
                    self.bump();
                }
                if self.t.kind != Tok::Keyword(Kw::While) {
                    return self.expected("while");
                }
                self.closed = false;
                self.condition()
            }
            Kw::Switch => {
                self.condition()?;
                self.last_block()
            }
            Kw::Try => {
                self.bump();
                self.block()?;
                let handled = matches!(self.t.kind, Tok::Keyword(Kw::Catch | Kw::Finally));
                if !handled {
                    return self.expected("catch");
                }
                if self.t.kind == Tok::Keyword(Kw::Catch) {
                    self.bump();
                    if self.t.kind == Tok::LParen {
                        self.brackets(false)?;
                    }
                    self.block()?;
                }
                if self.t.kind == Tok::Keyword(Kw::Finally) {
                    self.bump();
                    self.block()?;
                }
                self.closed = true;
                Ok(())
            }
            Kw::Return | Kw::Break | Kw::Continue | Kw::Throw | Kw::Var => {
                self.bump();
                match self.t.kind {
                    Tok::Semi | Tok::RBrace | Tok::Eof => Ok(()),
                    _ if self.t.newline => Ok(()),
                    _ => {
                        self.rescan();
                        self.expression()
                    }
                }
            }
            _ => self.expression(),
        }
    }

    /// Skips an expression, up to a token that can't continue it on the same line or starts a new statement on the
    /// next one.
    fn expression(&mut self) -> R<()> {
        // Whether an operand must come next.
        let mut operand = true;
        let mut ternaries = 0u32;
        loop {
            if operand {
                match self.t.kind {
                    Tok::Ident => {
                        let is_async = self.text() == "async";
                        self.bump();
                        let continues =
                            matches!(self.t.kind, Tok::Ident | Tok::Keyword(Kw::Function)) && !self.t.newline;
                        operand = is_async && continues;
                        continue;
                    }
                    Tok::Number | Tok::String | Tok::Template | Tok::Regex | Tok::Private => {
                        self.bump();
                        operand = false;
                    }
                    Tok::Keyword(Kw::Operand | Kw::Import) => {
                        self.bump();
                        operand = false;
                    }
                    Tok::Keyword(Kw::Unary) | Tok::Prefix | Tok::Sign | Tok::Update => {
                        // `new.target`.
                        let new = self.text() == "new";
                        self.next_operand();
                        if new && self.t.kind == Tok::Dot {
                            operand = false;
                        }
                    }
                    Tok::Keyword(Kw::Function) => {
                        self.bump();
                        if self.t.kind == Tok::Star {
                            self.bump();
                        }
                        if self.t.kind == Tok::Ident {
                            self.bump();
                        }
                        self.signature_and_body()?;
                        operand = false;
                    }
                    Tok::Keyword(Kw::Class) => {
                        while !matches!(self.t.kind, Tok::LBrace | Tok::Eof) {
                            self.bump();
                        }
                        self.block()?;
                        operand = false;
                    }
                    Tok::LParen | Tok::LBracket | Tok::LBrace => {
                        let paren = self.t.kind == Tok::LParen;
                        self.brackets(false)?;
                        operand = false;
                        // `(a): int => a`. Elsewhere a `:` ends a conditional's middle.
                        if paren && self.t.kind == Tok::Colon && ternaries == 0 {
                            self.bump();
                            self.ty()?;
                        }
                    }
                    _ => return self.unexpected(),
                }
                continue;
            }
            match self.t.kind {
                Tok::Dot | Tok::OptionalDot => {
                    let optional = self.t.kind == Tok::OptionalDot;
                    self.bump();
                    match self.t.kind {
                        Tok::Ident | Tok::Keyword(_) | Tok::Private => {
                            self.bump();
                        }
                        Tok::LParen | Tok::LBracket if optional => {}
                        _ => return self.expected("identifier"),
                    }
                }
                Tok::LParen | Tok::LBracket => self.brackets(false)?,
                Tok::Template => {
                    self.bump();
                }
                Tok::Update if !self.t.newline => {
                    self.bump();
                }
                Tok::Arrow => {
                    self.next_operand();
                    if self.t.kind == Tok::LBrace {
                        self.block()?;
                        // Nothing can be done with a function that has a block for a body, but listing it.
                        if self.t.kind != Tok::Comma && !(self.t.kind == Tok::Colon && ternaries > 0) {
                            return Ok(());
                        }
                    } else {
                        operand = true;
                    }
                }
                Tok::Question => {
                    ternaries += 1;
                    self.next_operand();
                    operand = true;
                }
                Tok::Colon if ternaries > 0 => {
                    ternaries -= 1;
                    self.next_operand();
                    operand = true;
                }
                Tok::Binary
                | Tok::Sign
                | Tok::Star
                | Tok::Lt
                | Tok::Gt
                | Tok::Assign
                | Tok::Comma
                | Tok::Keyword(Kw::Binary) => {
                    self.next_operand();
                    operand = true;
                }
                Tok::Ident if !self.t.newline && self.text() == "as" => {
                    self.bump();
                    self.ty()?;
                }
                _ if ternaries > 0 => return self.expected(":"),
                _ => return Ok(()),
            }
        }
    }

    /// Reads an operator; what follows it is an operand.
    fn next_operand(&mut self) {
        self.bump();
        self.rescan();
    }
}

/// Whether the last name is a type's: `Item`, `Controls.Button`.
pub(crate) fn is_type(path: &Path) -> bool {
    path.last().text.starts_with(char::is_uppercase)
}

fn join(path: &Path) -> String {
    let mut text = String::from(path.parts[0].text);
    for part in &path.parts[1..] {
        text.push('.');
        text.push_str(part.text);
    }
    text
}

/// A numeric literal's value.
pub(crate) fn number(text: &str) -> Option<f64> {
    let digits = |radix: u32| {
        let text = &text[2..];
        let value = text.chars().try_fold(0f64, |n, c| Some(n * f64::from(radix) + f64::from(c.to_digit(radix)?)));
        value.filter(|_| !text.is_empty())
    };
    match text.as_bytes() {
        [b'0', b'x' | b'X', ..] => digits(16),
        [b'0', b'o' | b'O', ..] => digits(8),
        [b'0', b'b' | b'B', ..] => digits(2),
        // `Infinity` and `nan` parse too.
        [b'0'..=b'9' | b'.', ..] => text.parse().ok(),
        _ => None,
    }
}

/// A string literal's text. Only for the few outside of JavaScript, such as an import's.
fn unquote(literal: &str) -> String {
    let inner = literal.get(1..literal.len() - 1).unwrap_or("");
    let mut text = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n') => text.push('\n'),
                Some('t') => text.push('\t'),
                Some(c) => text.push(c),
                None => {}
            },
            c => text.push(c),
        }
    }
    text
}
