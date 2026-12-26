//! A parsed document. Names and scripts are ranges of the source, by byte offset.

#[derive(Clone, Copy, Debug)]
pub(crate) struct Ident<'s> {
    pub text: &'s str,
    pub at: u32,
}

/// `anchors.fill`, `QtQuick.Controls`.
#[derive(Clone, Debug)]
pub(crate) struct Path<'s> {
    pub parts: Vec<Ident<'s>>,
}

impl<'s> Path<'s> {
    pub fn at(&self) -> u32 {
        self.parts[0].at
    }

    pub fn last(&self) -> Ident<'s> {
        self.parts[self.parts.len() - 1]
    }
}

#[derive(Debug, Default)]
pub(crate) struct Document<'s> {
    pub pragmas: Vec<Pragma<'s>>,
    pub imports: Vec<Import<'s>>,
    pub root: Option<Object<'s>>,
}

#[derive(Debug)]
pub(crate) struct Pragma<'s> {
    pub name: Ident<'s>,
    pub values: Vec<std::borrow::Cow<'s, str>>,
}

#[derive(Debug)]
pub(crate) struct Import<'s> {
    pub at: u32,
    pub target: Target,
    pub target_at: u32,
    pub version: Option<(u32, u32)>,
    pub alias: Option<Ident<'s>>,
}

#[derive(Debug)]
pub(crate) enum Target {
    Module(String),
    Path(String),
}

#[derive(Debug)]
pub(crate) struct Object<'s> {
    pub ty: Path<'s>,
    pub members: Vec<Member<'s>>,
}

#[derive(Debug)]
pub(crate) enum Member<'s> {
    Property(Property<'s>),
    /// `required name`.
    Required(Ident<'s>),
    Signal {
        name: Ident<'s>,
        params: Vec<Param<'s>>,
    },
    Method(Script),
    Enum {
        at: u32,
        name: Ident<'s>,
        values: Vec<EnumValue<'s>>,
    },
    Component {
        at: u32,
        name: Ident<'s>,
        object: Object<'s>,
    },
    Binding {
        name: Path<'s>,
        value: Value<'s>,
    },
    /// An object of the default property, or `font { bold: true }`.
    Object(Object<'s>),
    On {
        object: Object<'s>,
        target: Path<'s>,
    },
}

#[derive(Debug)]
pub(crate) struct EnumValue<'s> {
    pub name: Ident<'s>,
    pub value: Option<f64>,
    /// Of the value, or the name without one.
    pub at: u32,
}

#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Modifiers {
    pub default: bool,
    pub required: bool,
    pub readonly: bool,
    pub is_final: bool,
    pub is_virtual: bool,
    pub is_override: bool,
}

#[derive(Debug)]
pub(crate) struct Property<'s> {
    pub at: u32,
    pub modifiers: Modifiers,
    pub ty: Type,
    pub name: Ident<'s>,
    pub value: Option<Value<'s>>,
}

/// As written, without spaces.
#[derive(Clone, Debug)]
pub(crate) struct Type {
    pub list: bool,
    pub name: String,
}

#[derive(Debug)]
pub(crate) struct Param<'s> {
    pub name: Ident<'s>,
    pub ty: Option<Type>,
}

#[derive(Debug)]
pub(crate) enum Value<'s> {
    Script(Script),
    Object(Object<'s>),
    Array(Vec<Object<'s>>),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Script {
    pub kind: ScriptKind,
    pub start: u32,
    pub end: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScriptKind {
    Expression,
    /// `{ ... }`.
    Block,
    /// `if (a) b`.
    Statement,
    /// `function f() {}`, as a member of an object.
    Method,
}
