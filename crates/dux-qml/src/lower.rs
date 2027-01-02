//! From a parsed document to a [`Tree`].

use std::sync::Arc;

use rustc_hash::{FxHashMap, FxHashSet};

use crate::ast::{self, Ident, Member, Path, ScriptKind, Target, Value};
use crate::diagnostic::{Error, Lines};
use crate::js::{Analyzer, Edit, Literal, Role};
use crate::parser::is_type;
use crate::unit::*;

type R<T> = Result<T, Error>;

/// Where a function of the unit is in the source, for generating its code.
#[derive(Clone, Debug)]
pub(crate) struct Code {
    /// For stack traces: a method's name, or what is bound.
    pub name: Name,
    pub script: ast::Script,
    pub edits: Vec<Edit>,
}

pub(crate) struct Lowering<'s> {
    source: &'s str,
    lines: Lines<'s>,
    names: FxHashMap<Box<str>, Name>,
    analyzer: Analyzer,
    programs: crate::encoding::Programs,
    pub unit: Tree,
    pub code: Vec<Code>,
    pub errors: Vec<Error>,
    /// The object each object is written in.
    parents: Vec<u32>,
    /// The context of `qsTr`.
    context: String,
    /// The property or signal whose value is lowered.
    bound: &'s str,
}

/// Owned results of lowering just a header. No parsed nodes or references to the source survive.
pub(crate) struct Header {
    pub unit: Tree,
    globals: bool,
    context: String,
}

const NO_PARENT: u32 = u32::MAX;

/// Names in JavaScript's global object, which ids, properties, signals and methods can't take.
const GLOBALS: &[&str] = &[
    "Array",
    "ArrayBuffer",
    "Atomics",
    "Boolean",
    "DataView",
    "Date",
    "Error",
    "EvalError",
    "Float32Array",
    "Float64Array",
    "Function",
    "Infinity",
    "Int16Array",
    "Int32Array",
    "Int8Array",
    "JSON",
    "Map",
    "Math",
    "NaN",
    "Number",
    "Object",
    "Promise",
    "Proxy",
    "QT_TRANSLATE_NOOP",
    "QT_TRID_NOOP",
    "QT_TR_NOOP",
    "Qt",
    "RangeError",
    "ReferenceError",
    "Reflect",
    "RegExp",
    "Set",
    "SharedArrayBuffer",
    "String",
    "Symbol",
    "SyntaxError",
    "TypeError",
    "URIError",
    "URL",
    "URLSearchParams",
    "Uint16Array",
    "Uint32Array",
    "Uint8Array",
    "Uint8ClampedArray",
    "WeakMap",
    "WeakSet",
    "console",
    "decodeURI",
    "decodeURIComponent",
    "encodeURI",
    "encodeURIComponent",
    "escape",
    "eval",
    "gc",
    "isFinite",
    "isNaN",
    "parseFloat",
    "parseInt",
    "print",
    "qsTr",
    "qsTrId",
    "qsTranslate",
    "undefined",
    "unescape",
];

fn is_global(name: &str) -> bool {
    GLOBALS.binary_search(&name).is_ok()
}

fn starts_upper(name: &str) -> bool {
    name.starts_with(char::is_uppercase)
}

/// `onClicked`, `on_Foo`.
pub(crate) fn is_handler(name: &str) -> bool {
    name.strip_prefix("on").is_some_and(|rest| starts_upper(rest.trim_start_matches('_')))
}

/// What a handler is named for: `clicked` for `onClicked`, `_fooChanged` for `on_FooChanged`.
pub fn handled(handler: &str) -> Option<String> {
    let rest = handler.strip_prefix("on")?;
    let bare = rest.trim_start_matches('_');
    let first = bare.chars().next().filter(|c| c.is_uppercase())?;
    let lines = &rest[..rest.len() - bare.len()];
    Some(lines.chars().chain(first.to_lowercase()).chain(bare[first.len_utf8()..].chars()).collect())
}

fn pragma_values(pragma: &str) -> Option<&'static [&'static str]> {
    Some(match pragma {
        "Singleton" | "Strict" | "Internal" => &[],
        "ComponentBehavior" => &["Bound", "Unbound"],
        "ListPropertyAssignBehavior" => &["Append", "Replace", "ReplaceIfNotDefault"],
        "FunctionSignatureBehavior" => &["Ignored", "Enforced"],
        "NativeMethodBehavior" => &["AcceptThisObject", "RejectThisObject"],
        "ValueTypeBehavior" => &["Copy", "Reference", "Addressable", "Inaddressable", "Assertable"],
        _ => return None,
    })
}

impl<'s> Lowering<'s> {
    pub fn new(url: &str, source: &'s str) -> Self {
        let file = url.rsplit('/').next().unwrap_or(url);
        let context = file.rsplit_once('.').map_or(file, |(base, _)| base).to_owned();
        let mut lowering = Self {
            source,
            lines: Lines::new(source),
            names: FxHashMap::default(),
            analyzer: Analyzer::new(),
            programs: Default::default(),
            unit: Tree::default(),
            code: Vec::new(),
            errors: Vec::new(),
            parents: Vec::new(),
            context,
            bound: "",
        };
        lowering.unit.url = lowering.name(url);
        lowering
    }

    pub fn into_parts(self) -> (Tree, Vec<Code>, Lines<'s>, Vec<Error>) {
        (self.unit, self.code, self.lines, self.errors)
    }

    pub fn header(self) -> Header {
        Header { unit: self.unit, globals: self.analyzer.globals, context: self.context }
    }

    pub fn resume(&mut self, header: Header) {
        self.unit = header.unit;
        self.context = header.context;
        self.analyzer.globals = header.globals;
    }

    fn name(&mut self, text: &str) -> Name {
        intern(&mut self.names, text)
    }

    fn error(&mut self, at: u32, message: impl Into<String>) {
        self.errors.push(Error::new(at, message));
    }

    fn type_name(&mut self, text: &str) -> TypeName {
        match text.rsplit_once('.') {
            Some((qualifier, name)) => TypeName { qualifier: Some(self.name(qualifier)), name: self.name(name) },
            None => TypeName { qualifier: None, name: self.name(text) },
        }
    }

    /// Of a parameter or result, where a list is part of the name.
    fn value_type(&mut self, ty: &ast::Type) -> TypeName {
        if ty.list {
            return TypeName { qualifier: None, name: self.name(&format!("list<{}>", ty.name)) };
        }
        self.type_name(&ty.name)
    }

    fn script_type(&mut self, text: &str) -> TypeName {
        if text.starts_with("list<") {
            return TypeName { qualifier: None, name: self.name(text) };
        }
        self.type_name(text)
    }

    fn path_type(&mut self, path: &Path) -> TypeName {
        let (last, qualifier) = path.parts.split_last().expect("not empty");
        let qualifier = qualifier.iter().map(|p| p.text).collect::<Vec<_>>().join(".");
        TypeName { qualifier: (!qualifier.is_empty()).then(|| self.name(&qualifier)), name: self.name(last.text) }
    }

    // Documents

    pub fn document(&mut self, document: &ast::Document<'s>) {
        self.pragmas(&document.pragmas);
        for import in &document.imports {
            if import.alias.is_some_and(|a| is_global(a.text)) {
                self.analyzer.globals = false;
            }
            self.import(import);
        }
        self.body(document);
    }

    pub fn body(&mut self, document: &ast::Document<'s>) {
        if let Some(root) = &document.root {
            self.unit.components.push(Component { name: None, root: 0, outer: None, ids: Vec::new() });
            self.object(root, 0, NO_PARENT);
            self.resolve_ids();
        }
    }

    fn pragmas(&mut self, pragmas: &[ast::Pragma]) {
        for pragma in pragmas {
            let name = pragma.name.text;
            if name == "Translator" {
                match &pragma.values[..] {
                    [context] => self.context = context.to_string(),
                    _ => self.error(pragma.name.at, "Pragma Translator needs one value"),
                }
                continue;
            }
            let Some(known) = pragma_values(name) else {
                self.error(pragma.name.at, format!("Unknown pragma '{name}'"));
                continue;
            };
            for value in &pragma.values {
                if !known.contains(&&**value) {
                    self.error(pragma.name.at, format!("Unknown value '{value}' in pragma {name}"));
                }
            }
            if name == "Singleton" {
                self.unit.singleton = true;
                continue;
            }
            let name = self.name(name);
            let values = pragma.values.iter().map(|v| self.name(v)).collect();
            self.unit.pragmas.push((name, values));
        }
    }

    fn import(&mut self, import: &ast::Import) {
        let kind = match &import.target {
            Target::Module(name) => ImportKind::Module(self.name(name)),
            Target::Path(path) if path.ends_with(".js") || path.ends_with(".mjs") => {
                if import.alias.is_none() {
                    self.error(import.target_at, "Script import requires a qualifier");
                }
                ImportKind::Script(self.name(path))
            }
            Target::Path(path) => ImportKind::Directory(self.name(path)),
        };
        let alias = import.alias.map(|a| self.name(a.text));
        if let (ImportKind::Script(_), Some(ident)) = (&kind, import.alias)
            && self.unit.imports.iter().any(|i| i.alias == alias)
        {
            self.error(ident.at, "Script import qualifiers must be unique.");
        }
        let pos = self.lines.pos(import.at);
        self.unit.imports.push(Import { kind, version: import.version, alias, pos });
    }

    // Objects

    /// Adds an object and all in it. Its members go to the unit last, since objects inside follow it there.
    fn object(&mut self, object: &ast::Object<'s>, component: u32, parent: u32) -> u32 {
        let index = self.unit.objects.len() as u32;
        let ty = self.path_type(&object.ty);
        let is_component = &*ty.name == "Component";
        let pos = self.lines.pos(object.ty.at());
        self.unit.objects.push(Object { ty, component, pos, ..Object::default() });
        self.parents.push(parent);

        let mut out = Members::default();
        if is_component {
            self.component_body(object, component, index, &mut out);
        } else {
            out.handlers = own_handlers(&object.members);
            for member in &object.members {
                if let Err(e) = self.member(member, component, index, &mut out) {
                    self.errors.push(e);
                }
            }
        }

        let end = self.unit.objects.len() as u32;
        let target = &mut self.unit.objects[index as usize];
        target.end = end;
        target.id = out.id;
        target.properties = out.properties;
        target.signals = out.signals;
        target.methods = out.methods;
        target.enums = out.enums;
        target.bindings = out.bindings;
        index
    }

    /// `Component { id: a; Item {} }`.
    fn component_body(&mut self, object: &ast::Object<'s>, component: u32, index: u32, out: &mut Members<'_>) {
        let at = object.ty.at();
        let mut bodies = 0;
        for member in &object.members {
            match member {
                Member::Binding { name, value } if name.parts.len() == 1 && name.parts[0].text == "id" => {
                    if let Err(e) = self.id(name.at(), value, component, index, out) {
                        self.errors.push(e);
                    }
                }
                Member::Object(body) if is_type(&body.ty) => {
                    bodies += 1;
                    if bodies > 1 {
                        continue;
                    }
                    let inner = self.unit.components.len() as u32;
                    let root = self.unit.objects.len() as u32;
                    self.unit.components.push(Component { name: None, root, outer: Some(component), ids: Vec::new() });
                    self.object(body, inner, index);
                    let pos = self.lines.pos(body.ty.at());
                    out.bindings.push(Binding { name: self.name(""), pos, value: Bound::Object(root) });
                }
                Member::Property(_) | Member::Required(_) => {
                    self.error(at, "Component objects cannot declare new properties.");
                }
                Member::Signal { .. } => self.error(at, "Component objects cannot declare new signals."),
                Member::Method(_) => self.error(at, "Component objects cannot declare new functions."),
                Member::Binding { name, .. } | Member::Object(ast::Object { ty: name, .. }) => {
                    self.error(name.at(), "Component elements may not contain properties other than id");
                }
                Member::On { target, .. } => {
                    self.error(target.at(), "Component elements may not contain properties other than id");
                }
                Member::Enum { at, .. } => self.error(*at, "Component objects cannot declare new enums."),
                Member::Component { at, .. } => {
                    self.error(*at, "Component objects cannot declare inline components.");
                }
            }
        }
        match bodies {
            0 => self.error(at, "Cannot create empty component specification"),
            1 => {}
            _ => self.error(at, "Invalid component body specification"),
        }
    }

    fn member<'a>(&mut self, member: &'a Member<'s>, component: u32, object: u32, out: &mut Members<'a>) -> R<()> {
        match member {
            Member::Property(property) => self.property(property, component, object, out),
            Member::Required(name) => {
                let pos = self.lines.pos(name.at);
                let name = self.name(name.text);
                out.properties.push(Property {
                    name,
                    ty: PropertyType::Inherited,
                    readonly: false,
                    fixed: false,
                    required: true,
                    default: false,
                    is_final: false,
                    is_virtual: false,
                    is_override: false,
                    alias: None,
                    pos,
                });
                Ok(())
            }
            Member::Signal { name, params } => {
                self.declare(*name, "Signal", &mut out.signal_names)?;
                let params = params.iter().map(|p| (self.name(p.name.text), p.ty.as_ref().map(|t| self.value_type(t))));
                let params = params.collect();
                let pos = self.lines.pos(name.at);
                out.signals.push(Signal { name: self.name(name.text), params, pos });
                Ok(())
            }
            Member::Method(script) => {
                let function = self.function(*script, Role::Method, component, object)?;
                let Lowered::Function(index) = function else { unreachable!("a method is no literal") };
                let name = self.unit.functions[index as usize].name.clone();
                let after = script.start as usize + "function".len();
                let at = (after + self.source[after..].find(&*name).unwrap_or(0)) as u32;
                out.methods.push(index);
                if starts_upper(&name) {
                    self.error(at, "Method names cannot begin with an upper case letter");
                } else if is_global(&name) {
                    self.error(at, "Illegal method name");
                } else if !out.method_names.insert(name) {
                    self.error(at, "Duplicate method name");
                }
                Ok(())
            }
            Member::Enum { at, name, values } => self.enumeration(*at, *name, values, out),
            Member::Component { at, name, object: root } => {
                if component != 0 && self.unit.components[component as usize].name.is_some() {
                    return Err(Error::new(*at, "Nested inline components are not supported"));
                }
                if !starts_upper(name.text) {
                    return Err(Error::new(name.at, "Type name must be upper case"));
                }
                if self.unit.components.iter().any(|c| c.name.as_deref() == Some(name.text)) {
                    return Err(Error::new(*at, "Inline component names must be unique per file"));
                }
                let inner = self.unit.components.len() as u32;
                let first = self.unit.objects.len() as u32;
                let name = Some(self.name(name.text));
                self.unit.components.push(Component { name, root: first, outer: None, ids: Vec::new() });
                self.object(root, inner, object);
                Ok(())
            }
            Member::Binding { name, value } => self.binding(name, value, component, object, out),
            Member::Object(inner) if is_type(&inner.ty) => {
                let index = self.object(inner, component, object);
                let pos = self.lines.pos(inner.ty.at());
                let name = self.name("");
                out.bindings.push(Binding { name, pos, value: Bound::Object(index) });
                Ok(())
            }
            Member::Object(group) => {
                let mut inner = Members::default();
                for member in &group.members {
                    let result = match member {
                        Member::Binding { .. } | Member::On { .. } => {
                            self.member(member, component, object, &mut inner)
                        }
                        Member::Object(group) if !is_type(&group.ty) => {
                            self.member(member, component, object, &mut inner)
                        }
                        _ => Err(Error::new(group.ty.at(), "Invalid use of a grouped property")),
                    };
                    if let Err(e) = result {
                        self.errors.push(e);
                    }
                }
                if let Some(id) = inner.id {
                    let pos = self.lines.pos(group.ty.at());
                    inner.bindings.push(Binding { name: self.name("id"), pos, value: Bound::Id(id) });
                }
                let bindings = self.group(&group.ty.parts, &mut out.bindings);
                for binding in inner.bindings {
                    if !push_binding(bindings, binding) {
                        self.errors.push(Error::new(group.ty.at(), DUPLICATE));
                    }
                }
                Ok(())
            }
            Member::On { object: inner, target } => {
                let index = self.object(inner, component, object);
                self.bind(target, Bound::On(index), &mut out.bindings)
            }
        }
    }

    /// Checks a declared name.
    fn declare<'a>(&mut self, name: Ident<'a>, what: &str, seen: &mut FxHashSet<&'a str>) -> R<()> {
        if starts_upper(name.text) {
            return Err(Error::new(name.at, format!("{what} names cannot begin with an upper case letter")));
        }
        let lower = what.to_lowercase();
        if is_global(name.text) {
            return Err(Error::new(name.at, format!("Illegal {lower} name")));
        }
        if !seen.insert(name.text) {
            return Err(Error::new(name.at, format!("Duplicate {lower} name")));
        }
        Ok(())
    }

    fn property<'a>(
        &mut self,
        property: &'a ast::Property<'s>,
        component: u32,
        object: u32,
        out: &mut Members<'a>,
    ) -> R<()> {
        self.declare(property.name, "Property", &mut out.property_names)?;
        let modifiers = property.modifiers;
        if modifiers.default && out.properties.iter().any(|p| p.default) {
            self.error(property.at, "Duplicate default property");
        }
        let is_alias = !property.ty.list && property.ty.name == "alias";
        let mut alias = None;
        let ty = if is_alias {
            alias = Some(self.alias(property)?);
            PropertyType::Alias
        } else if property.ty.list {
            PropertyType::List(self.type_name(&property.ty.name))
        } else {
            if property.ty.name == "void" {
                self.error(property.at, "Expected property type");
            }
            PropertyType::Named(self.type_name(&property.ty.name))
        };
        if modifiers.readonly && property.value.is_none() && !modifiers.required {
            self.error(property.at, "Read-only properties require an initializer.");
        }
        let clash = match (modifiers.is_virtual, modifiers.is_final, modifiers.is_override) {
            (_, true, true) => "'override' is redundant when a property is marked as 'final'",
            (true, true, _) => {
                "The 'virtual' cannot be combined with 'final', as these attributes are mutually exclusive"
            }
            (true, _, true) => {
                "'virtual' is redundant when overriding a property. The 'override' must only be used when actually \
                 overriding an existing property; using it on a new property is an error."
            }
            _ => "",
        };
        if !clash.is_empty() {
            self.error(property.at, clash);
        }
        let pos = self.lines.pos(property.at);
        let name = self.name(property.name.text);
        out.properties.push(Property {
            name: name.clone(),
            ty,
            readonly: modifiers.readonly,
            fixed: false,
            required: modifiers.required,
            default: modifiers.default,
            is_final: modifiers.is_final,
            is_virtual: modifiers.is_virtual,
            is_override: modifiers.is_override,
            alias,
            pos,
        });
        if !is_alias && let Some(value) = &property.value {
            self.bound = property.name.text;
            let role = if out.handlers.contains(property.name.text) { Role::Handler } else { Role::Binding };
            let bound = self.value(value, role, component, object)?;
            if let Some(p) = out.properties.last_mut() {
                let literal = matches!(bound, Bound::Bool(_) | Bound::Number(_) | Bound::String(_) | Bound::Null);
                p.fixed = p.readonly && !p.required && literal;
            }
            let pos = self.lines.pos(property.name.at);
            if !push_binding(&mut out.bindings, Binding { name, pos, value: bound }) {
                return Err(Error::new(property.name.at, DUPLICATE));
            }
        }
        Ok(())
    }

    /// `id`, `id.property` or `id.group.property`.
    fn alias(&mut self, property: &ast::Property) -> R<Vec<Name>> {
        let invalid = "Invalid alias reference. An alias reference must be specified as <id>, <id>.<property> or \
                       <id>.<value property>.<property>";
        let script = match &property.value {
            None => return Err(Error::new(property.at, "No property alias location")),
            Some(Value::Script(script)) => *script,
            Some(Value::Object(object)) => return Err(Error::new(object.ty.at(), "Invalid alias location")),
            Some(Value::Array(_)) => return Err(Error::new(property.at, "Invalid alias location")),
        };
        let mut lexer = crate::lexer::Lexer::new(&self.source[..script.end as usize]);
        lexer.pos = script.start as usize;
        let mut path = Vec::new();
        loop {
            use crate::lexer::Tok;
            let t = lexer.next(false);
            if t.kind != Tok::Ident {
                let message = if path.is_empty() { "Invalid alias location" } else { invalid };
                return Err(Error::new(script.start, message));
            }
            path.push(self.name(lexer.text(t)));
            match lexer.next(false).kind {
                Tok::Dot | Tok::OptionalDot => {}
                Tok::Eof => break,
                _ => return Err(Error::new(script.start, invalid)),
            }
        }
        if path.len() > 3 {
            return Err(Error::new(script.start, invalid));
        }
        Ok(path)
    }

    fn enumeration(&mut self, at: u32, name: Ident, values: &[ast::EnumValue], out: &mut Members) -> R<()> {
        if !starts_upper(name.text) {
            return Err(Error::new(at, "Scoped enum names must begin with an upper case letter"));
        }
        let interned = self.name(name.text);
        if out.enums.iter().any(|(n, _)| *n == interned) {
            return Err(Error::new(at, "Duplicate scoped enum name"));
        }
        let mut next = 0f64;
        let mut list: Vec<(Name, i32)> = Vec::with_capacity(values.len());
        for value in values {
            if !starts_upper(value.name.text) {
                return Err(Error::new(value.name.at, "Enum names must begin with an upper case letter"));
            }
            let number = value.value.unwrap_or(next);
            if number.fract() != 0.0 {
                return Err(Error::new(value.at, "Enum value must be an integer"));
            }
            if number < f64::from(i32::MIN) || number > f64::from(i32::MAX) {
                return Err(Error::new(value.at, "Enum value out of range"));
            }
            next = number + 1.0;
            list.push((self.name(value.name.text), number as i32));
        }
        out.enums.push((interned, list));
        Ok(())
    }

    // Bindings

    fn id(&mut self, at: u32, value: &Value, component: u32, object: u32, out: &mut Members) -> R<()> {
        let Value::Script(script) = value else { return Err(Error::new(at, "Invalid use of id property")) };
        let text = &self.source[script.start as usize..script.end as usize];
        // `id: "name"` is accepted by Qt.
        let quoted = text.len() >= 2 && text.starts_with(['"', '\'']) && text.ends_with(['"', '\'']);
        let id = if quoted { &text[1..text.len() - 1] } else { text };
        let message = match id.chars().next() {
            None => "Invalid empty ID",
            Some(c) if c.is_uppercase() => "IDs cannot start with an uppercase letter",
            Some(c) if !c.is_alphabetic() && c != '_' => "IDs must start with a letter or underscore",
            _ if !id.chars().all(|c| c.is_alphanumeric() || c == '_') => {
                "IDs must contain only letters, numbers, and underscores"
            }
            _ if is_global(id) => "ID illegally masks global JavaScript property",
            _ if out.id.is_some() => return Err(Error::new(at, "Property value set multiple times")),
            _ => "",
        };
        if !message.is_empty() {
            return Err(Error::new(script.start, message));
        }
        let name = self.name(id);
        let ids = &mut self.unit.components[component as usize].ids;
        out.id = Some(ids.len() as u32);
        ids.push((name, object));
        Ok(())
    }

    fn binding(&mut self, path: &Path<'s>, value: &Value<'s>, component: u32, object: u32, out: &mut Members) -> R<()> {
        let last = path.last();
        self.bound = last.text;
        if path.parts.len() == 1 && last.text == "id" {
            return self.id(last.at, value, component, object, out);
        }
        if is_type(path) {
            return Err(Error::new(path.at(), "Invalid use of a type name as a property"));
        }
        let role = if is_handler(last.text) { Role::Handler } else { Role::Binding };
        let bound = self.value(value, role, component, object)?;
        self.bind(path, bound, &mut out.bindings)
    }

    /// Puts a value where `path` says, in groups for all but its last name.
    fn bind(&mut self, path: &Path, value: Bound, bindings: &mut Vec<Binding>) -> R<()> {
        let (last, groups) = path.parts.split_last().expect("not empty");
        let bindings = self.group(groups, bindings);
        let binding = Binding { name: self.name(last.text), pos: self.lines.pos(path.at()), value };
        push_binding(bindings, binding).then_some(()).ok_or_else(|| Error::new(path.at(), DUPLICATE))
    }

    /// The bindings of a group, which can be written in several places.
    fn group<'b>(&mut self, path: &[Ident], mut bindings: &'b mut Vec<Binding>) -> &'b mut Vec<Binding> {
        for part in path {
            let at = bindings.iter().position(|b| *b.name == *part.text && matches!(b.value, Bound::Group(_)));
            let at = at.unwrap_or_else(|| {
                let pos = self.lines.pos(part.at);
                bindings.push(Binding { name: self.name(part.text), pos, value: Bound::Group(Vec::new()) });
                bindings.len() - 1
            });
            let Bound::Group(inner) = &mut bindings[at].value else { unreachable!("just checked") };
            bindings = inner;
        }
        bindings
    }

    fn value(&mut self, value: &Value<'s>, role: Role, component: u32, object: u32) -> R<Bound> {
        Ok(match value {
            Value::Object(inner) => Bound::Object(self.object(inner, component, object)),
            Value::Array(objects) => {
                Bound::List(objects.iter().map(|o| Bound::Object(self.object(o, component, object))).collect())
            }
            Value::Script(script) => match self.function(*script, role, component, object)? {
                Lowered::Literal(literal) => self.literal(literal),
                Lowered::Function(index) if role == Role::Handler => Bound::Handler(index),
                Lowered::Function(index) => Bound::Script(index),
            },
        })
    }

    fn literal(&mut self, literal: Literal) -> Bound {
        match literal {
            Literal::Bool(b) => Bound::Bool(b),
            Literal::Number(n) => Bound::Number(n),
            Literal::String(s) => Bound::String(self.name(&s)),
            Literal::Null => Bound::Null,
            Literal::Undefined => Bound::Undefined,
            Literal::Translation { context, text, comment, plural, id } => {
                let context = context.unwrap_or_else(|| self.context.clone());
                Bound::Translation(Box::new(Translation {
                    context: self.name(&context),
                    text: self.name(&text),
                    comment: self.name(&comment),
                    plural,
                    id,
                }))
            }
        }
    }

    // Functions

    fn function(&mut self, script: ast::Script, role: Role, component: u32, object: u32) -> R<Lowered> {
        let names = &mut self.names;
        let analysis = self.analyzer.analyze(self.source, script, role, &mut |text| intern(names, text))?;
        if let Some(literal) = analysis.literal {
            return Ok(Lowered::Literal(literal));
        }
        let kind = match role {
            Role::Binding => FunctionKind::Binding,
            Role::Handler if analysis.is_function => FunctionKind::HandlerFunction,
            Role::Handler => FunctionKind::Handler,
            Role::Method => FunctionKind::Method,
            Role::File => FunctionKind::Script,
        };
        let params = analysis
            .params
            .iter()
            .map(|(name, ty)| Param { name: self.name(name), ty: ty.as_deref().map(|t| self.script_type(t)) })
            .collect();
        let returns = analysis.returns.as_deref().map(|t| Box::new(self.script_type(t)));
        let free =
            analysis.free.iter().map(|(name, written)| Free { name: self.name(name), id: None, written: *written });
        let mut free: Box<[Free]> = free.collect();
        if !analysis.functions.is_empty() {
            let replaced = Free { name: self.name(REPLACED), id: None, written: true };
            free = free.into_iter().chain([replaced]).collect();
        }
        let function = Function {
            name: self.name(&analysis.name),
            kind,
            params,
            returns,
            component,
            object,
            pos: self.lines.pos(script.start),
            free,
            shown: match role {
                Role::Binding | Role::Handler => self.name(&format!("expression for {}", self.bound)),
                Role::Method | Role::File => self.name(&analysis.name),
            },
            places: analysis.places.iter().map(|&(op, at)| (op, self.lines.pos(script.start + at))).collect(),
            native: analysis.native.map(|n| self.programs.intern(n)),
            #[cfg(feature = "profile-qml")]
            rejection: self.name(analysis.rejection),
            is_generator: analysis.is_generator,
            uses_arguments: analysis.uses_arguments,
            gives_function: analysis.gives_function,
            gives_nothing: analysis.gives_nothing,
        };
        if role == Role::File {
            let members = analysis.members.iter().map(|m| self.name(m)).collect();
            let script = self.unit.script.get_or_insert_default();
            (script.members, script.uses_this) = (members, analysis.uses_this);
        }
        self.unit.functions.push(function);
        let name = self.unit.functions[self.unit.functions.len() - 1].shown.clone();
        self.code.push(Code { name, script, edits: analysis.edits });
        let at = self.unit.functions.len() as u32 - 1;
        for f in analysis.functions {
            self.declared(f);
        }
        Ok(Lowered::Function(at))
    }

    fn declared(&mut self, f: crate::js::Declared) {
        let name = self.name(&f.name);
        let function = Function {
            name: name.clone(),
            kind: FunctionKind::Declared,
            params: f.params.iter().map(|p| Param { name: self.name(p), ty: None }).collect(),
            returns: None,
            component: 0,
            object: 0,
            pos: self.lines.pos(f.start),
            free: f.free.iter().map(|n| Free { name: self.name(n), id: None, written: false }).collect(),
            shown: name,
            places: f.places.iter().map(|&(op, at)| (op, self.lines.pos(at))).collect(),
            native: Some(self.programs.intern(f.native)),
            #[cfg(feature = "profile-qml")]
            rejection: self.name(""),
            is_generator: false,
            uses_arguments: false,
            gives_function: false,
            gives_nothing: false,
        };
        self.unit.functions.push(function);
    }

    /// Fills in [`Free::id`] where no choice of the engine's can change what the name means.
    ///
    /// Any object with a parent may turn out to be a component of its own, which hides the ids in it from outside. An
    /// id is surely seen from an object only when it is that object's own or that of one it is written in, and when no
    /// nearer object has the same id.
    fn resolve_ids(&mut self) {
        let mut ids: FxHashMap<Name, Vec<(u32, u32, u32)>> = FxHashMap::default();
        for (component, c) in self.unit.components.iter().enumerate() {
            for (position, (name, object)) in c.ids.iter().enumerate() {
                ids.entry(name.clone()).or_default().push((*object, component as u32, position as u32));
            }
        }
        if ids.is_empty() {
            return;
        }
        let (objects, components, parents) = (&self.unit.objects, &self.unit.components, &self.parents);
        let find = |name: &Name, from: u32| -> Option<(u32, u32)> {
            let candidates = ids.get(name)?;
            // Towards the root, with the part of the tree already passed.
            let mut at = from;
            loop {
                let object = &objects[at as usize];
                if let Some(&(_, component, position)) = candidates.iter().find(|(o, ..)| *o == at) {
                    return Some((component, position));
                }
                // One below `at` that isn't above `from`: seen or not, depending on what is a component.
                if candidates.iter().any(|(o, ..)| (at..object.end).contains(o)) {
                    return None;
                }
                let component = &components[object.component as usize];
                if component.root == at && component.outer.is_none() {
                    return None;
                }
                at = parents[at as usize];
            }
        };
        for function in &mut self.unit.functions {
            for free in &mut function.free {
                free.id = find(&free.name, function.object);
            }
        }
    }

    // Scripts

    /// A `.js` file. The script starts after the `.pragma` and `.import` lines.
    pub fn script_header(&mut self) -> usize {
        let mut script = Script::default();
        let mut at = 0;
        // Directives come first, among comments.
        let mut lexer = crate::lexer::Lexer::new(self.source);
        loop {
            use crate::lexer::Tok;
            let t = lexer.next(true);
            if t.kind != Tok::Dot {
                break;
            }
            let line_end =
                self.source[t.start as usize..].find('\n').map_or(self.source.len(), |l| t.start as usize + l);
            let line = &self.source[t.start as usize..line_end];
            let result = if line.starts_with(".pragma") {
                script.library = true;
                match line.split_whitespace().nth(1).map(|w| w.trim_end_matches(';')) {
                    Some("library") => Ok(()),
                    _ => Err(Error::new(t.start, "Syntax error")),
                }
            } else if line.starts_with(".import") {
                self.script_import(t.start, line)
            } else {
                Err(Error::new(t.start, "Syntax error"))
            };
            if let Err(e) = result {
                self.errors.push(e);
            }
            at = line_end;
            lexer.pos = line_end;
        }
        self.unit.script = Some(script);
        self.analyzer.globals = !self.unit.imports.iter().any(|i| i.alias.as_deref().is_some_and(is_global));
        at
    }

    pub fn script_body(&mut self, at: usize) {
        let whole = ast::Script { kind: ScriptKind::Statement, start: at as u32, end: self.source.len() as u32 };
        self.analyzer.library = self.unit.script.as_ref().is_some_and(|s| s.library);
        if let Err(e) = self.function(whole, Role::File, 0, 0) {
            self.errors.push(e);
        }
    }

    /// An `.mjs` file. Returns the statement its code starts with.
    pub fn module_file(&mut self, analysis: Result<crate::module::Module, Error>) -> String {
        let module = match analysis {
            Ok(m) => m,
            Err(e) => {
                self.errors.push(e);
                return String::new();
            }
        };
        let script = crate::js::apply(self.source, &module.edits);
        let mut free: Vec<(String, bool)> = Vec::new();
        for (i, (path, at)) in module.imports.iter().enumerate() {
            let alias = crate::module::alias(i as u32);
            let kind = ImportKind::Script(self.name(path));
            let (alias, pos) = (self.name(&alias), self.lines.pos(*at));
            free.push((alias.to_string(), false));
            self.unit.imports.push(Import { kind, version: None, alias: Some(alias), pos });
        }
        let needs = module.needs.iter().map(|(i, n)| (*i, self.name(n))).collect();
        let members = module.exports.iter().map(|e| self.name(e)).collect();
        let module_info = crate::unit::Module { needs, stars: module.stars };
        self.unit.script = Some(Script { library: true, members, uses_this: false, module: Some(module_info) });
        let whole = ast::Script { kind: ScriptKind::Statement, start: 0, end: script.len() as u32 };
        let names = &mut self.names;
        let analysis = match self.analyzer.analyze(&script, whole, Role::File, &mut |text| intern(names, text)) {
            Ok(a) => a,
            Err(e) => {
                self.errors.push(Error::new(0, e.message));
                return String::new();
            }
        };
        let more: Vec<_> = analysis.free.into_iter().filter(|(n, _)| !free.iter().any(|f| f.0 == *n)).collect();
        free.extend(more);
        let free = free.into_iter().map(|(name, written)| Free { name: self.name(&name), id: None, written });
        let free = free.collect();
        let name = self.name("");
        #[cfg(feature = "profile-qml")]
        let rejection = self.name("module");
        self.unit.functions.push(Function {
            name: name.clone(),
            kind: FunctionKind::Script,
            params: Box::default(),
            returns: None,
            component: 0,
            object: 0,
            pos: self.lines.pos(0),
            free,
            shown: name.clone(),
            places: Box::default(),
            native: None,
            #[cfg(feature = "profile-qml")]
            rejection,
            is_generator: true,
            uses_arguments: false,
            gives_function: false,
            gives_nothing: false,
        });
        let whole = ast::Script { kind: ScriptKind::Statement, start: 0, end: self.source.len() as u32 };
        self.code.push(Code { name, script: whole, edits: module.edits });
        module.prefix
    }

    /// `.import "other.js" as Other`, `.import QtQuick 2.0 as Quick`.
    fn script_import(&mut self, at: u32, line: &str) -> R<()> {
        // The same as in a document, after the dot.
        let text = format!(" {}", &line[1..]);
        let (document, errors, _) = crate::parser::Parser::new(&text).parse();
        let Some(import) = document.imports.into_iter().next() else {
            let error = errors.into_iter().next();
            return Err(error.map_or(Error::new(at, "Syntax error"), |e| Error::new(at + e.at, e.message)));
        };
        if import.alias.is_none() {
            return Err(Error::new(at, "Script import requires a qualifier"));
        }
        self.import(&ast::Import { at, target_at: at, ..import });
        Ok(())
    }
}

enum Lowered {
    Literal(Literal),
    Function(u32),
}

/// What an object collects while its members are lowered.
#[derive(Default)]
struct Members<'a> {
    id: Option<u32>,
    properties: Vec<Property>,
    signals: Vec<Signal>,
    methods: Vec<u32>,
    enums: Vec<(Name, Vec<(Name, i32)>)>,
    bindings: Vec<Binding>,
    property_names: FxHashSet<&'a str>,
    signal_names: FxHashSet<&'a str>,
    method_names: FxHashSet<Name>,
    /// The properties whose value is a handler, see [`own_handlers`].
    handlers: FxHashSet<&'a str>,
}

/// The declared properties named like the handler of a signal or property declared beside them, whose value is that
/// handler.
fn own_handlers<'a>(members: &'a [Member]) -> FxHashSet<&'a str> {
    let properties =
        || members.iter().filter_map(|m| if let Member::Property(p) = m { Some(p.name.text) } else { None });
    let named = properties().filter(|name| is_handler(name));
    named
        .filter(|name| {
            let Some(signal) = handled(name) else { return false };
            let of = signal.strip_suffix("Changed");
            members.iter().any(|m| match m {
                Member::Signal { name, .. } => name.text == signal,
                Member::Property(p) => p.name.text == signal || of == Some(p.name.text),
                _ => false,
            })
        })
        .collect()
}

const DUPLICATE: &str = "Property value set multiple times";

/// Adds a binding. False when the property has one already; objects of the default property and `Type on property` can
/// be many.
fn push_binding(bindings: &mut Vec<Binding>, binding: Binding) -> bool {
    let many = |b: &Binding| b.name.is_empty() || matches!(b.value, Bound::On(_) | Bound::Group(_) | Bound::Id(_));
    if !many(&binding) && bindings.iter().any(|b| b.name == binding.name && !many(b)) {
        return false;
    }
    if let Bound::Group(inner) = binding.value {
        // The same group from another place.
        let known = bindings.iter_mut().find(|b| b.name == binding.name && matches!(b.value, Bound::Group(_)));
        if let Some(Binding { value: Bound::Group(known), .. }) = known {
            return inner.into_iter().all(|b| push_binding(known, b));
        }
        bindings.push(Binding { value: Bound::Group(inner), ..binding });
        return true;
    }
    bindings.push(binding);
    true
}

fn intern(names: &mut FxHashMap<Box<str>, Name>, text: &str) -> Name {
    if let Some(name) = names.get(text) {
        return name.clone();
    }
    let name: Name = Arc::from(text);
    names.insert(text.into(), name.clone());
    name
}
