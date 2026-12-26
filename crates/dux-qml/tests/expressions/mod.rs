//! Expressions made from choices, and what their names are, in JavaScript and for `Native` programs.

use std::cell::Cell;
use std::fmt::Write;

use dux_qml::native::{Called, Host, Value, number_to_string};
use dux_qml::unit::Function;

/// Where an expression's shape comes from.
pub trait Choices {
    /// One of the numbers below `n`.
    fn below(&mut self, n: usize) -> usize;

    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())]
    }
}

/// What the names in the expressions are, as JavaScript and as test values. `o` and `p` are objects, `T` and `U`
/// types of which `o` and `p` are.
pub const NAMES: &[(&str, &str)] = &[
    ("u", "undefined"),
    ("n", "null"),
    ("t", "true"),
    ("f", "false"),
    ("z", "0"),
    ("m", "-0"),
    ("i", "3"),
    ("h", "-2.5"),
    ("w", "1e21"),
    ("e", "1.5e-7"),
    ("q", "NaN"),
    ("I", "Infinity"),
    ("s", "'ab'"),
    ("k", "''"),
    ("l", "'5'"),
    ("g", "'\u{1f600}é'"),
    ("b7", "'7'"),
];

pub const PRELUDE: &str = "\
    class T {}; class U {};\n\
    const $as = (v, t) => v instanceof t ? v : null;\n\
    let calls = 0;\n\
    const first = (v) => { calls++; return v };\n\
    const fail = () => { calls++; throw 1 };\n\
    const refused = first;\n\
    const Qt = { alpha: (v) => v };\n\
    const o = Object.assign(new T(), { a: 1, b: 'x', c: null, name: 'o', 7: 'seven', first, fail, refused });\n\
    const p = Object.assign(new U(), { a: o, b: undefined, c: 0.5, name: 'p' });\n\
    const show = (v) => v === null ? 'null' : typeof v === 'object' ? 'object ' + v.name\n\
        : typeof v === 'function' ? 'function' : typeof v + ' ' + (Object.is(v, -0) ? '-0' : v);\n\
    const attempt = (f) => { calls = 0; let r; try { r = show(f()) } catch (e) { r = 'throws' } return r + ' ' + calls };\n";

fn named(name: &str) -> Option<Value<char>> {
    Some(match name {
        "u" | "undefined" => Value::Undefined,
        "n" => Value::Null,
        "t" => Value::Bool(true),
        "f" => Value::Bool(false),
        "z" => Value::Number(0.0),
        "m" => Value::Number(-0.0),
        "i" => Value::Number(3.0),
        "h" => Value::Number(-2.5),
        "w" => Value::Number(1e21),
        "e" => Value::Number(1.5e-7),
        "q" => Value::Number(f64::NAN),
        "I" => Value::Number(f64::INFINITY),
        "s" => Value::String("ab".into()),
        "k" => Value::String("".into()),
        "l" => Value::String("5".into()),
        "g" => Value::String("\u{1f600}é".into()),
        "b7" => Value::String("7".into()),
        "o" | "p" | "T" | "U" | "Qt" => Value::Object(name.chars().next()?),
        // Not declared.
        _ => return None,
    })
}

pub struct Env<'f>(&'f Function, Cell<u32>);

impl<'f> Env<'f> {
    pub fn new(function: &'f Function) -> Self {
        Self(function, Cell::new(0))
    }

    /// How many calls had an effect.
    pub fn calls(&self) -> u32 {
        self.1.get()
    }

    fn call_named(&self, name: &str, args: &[Value<char>]) -> Called<Self> {
        let first = args.first().cloned().unwrap_or(Value::Undefined);
        match name {
            "first" => self.1.set(self.1.get() + 1),
            "fail" => {
                self.1.set(self.1.get() + 1);
                return Some(Err(()));
            }
            "alpha" => {}
            _ => return None,
        }
        Some(Ok(first))
    }
}

impl Host for Env<'_> {
    type Object = char;
    type Error = ();

    fn call(&self, object: &Value<char>, name: &str, args: &[Value<char>]) -> Called<Self> {
        match (object, name) {
            (Value::Object('o'), "first" | "fail") | (Value::Object('Q'), "alpha") => self.call_named(name, args),
            _ => None,
        }
    }

    fn call_free(&self, free: u32, args: &[Value<char>]) -> Called<Self> {
        self.call_named(&self.0.free[free as usize].name, args)
    }

    fn load(&self, free: u32) -> Option<Value<char>> {
        named(&self.0.free[free as usize].name)
    }

    fn get(&self, object: &char, name: &str) -> Option<Value<char>> {
        Some(match (object, name) {
            ('o', "a") => Value::Number(1.0),
            ('o', "b") => Value::String("x".into()),
            ('o', "c") => Value::Null,
            ('o', "7") => Value::String("seven".into()),
            ('o' | 'p', "name") => Value::String(object.to_string().into()),
            ('p', "a") => Value::Object('o'),
            ('p', "c") => Value::Number(0.5),
            ('o' | 'p', _) => Value::Undefined,
            _ => return None,
        })
    }

    fn is(&self, object: &char, ty: &char) -> Option<bool> {
        match ty {
            'T' => Some(*object == 'o'),
            'U' => Some(*object == 'p'),
            _ => None,
        }
    }
}

/// An expression in QML and the same in JavaScript, which differ in `as`.
pub fn expression(r: &mut impl Choices, depth: u32, out: &mut (String, String)) {
    let both = |out: &mut (String, String), text: &str| {
        out.0.push_str(text);
        out.1.push_str(text);
    };
    let kind = if depth == 0 { r.below(4) } else { r.below(20) };
    match kind {
        0 => {
            let literal = r.pick(&["0", "1", "2.75", "1e300", "'x'", "''", "true", "null", "undefined", "7"]);
            both(out, literal);
        }
        1 | 2 => {
            let (name, _) = r.pick(NAMES);
            both(out, name);
        }
        3 | 4 => {
            let member = r.pick(&[
                "o[7]",
                "o[b7]",
                "p['a'][s]",
                "o?.[i]",
                "n?.[i]",
                "Qt.alpha(o).a",
                "o.a",
                "p.a.b",
                "p.a",
                "o",
                "p.c",
                "o['b']",
                "p.b",
                "o.c",
                "missing",
                "s.length",
            ]);
            both(out, member);
        }
        5 => {
            let object = r.pick(&["o", "p", "u", "n", "g", "(p.b)", "o.c", "p.a"]);
            both(out, object);
            for _ in 0..=r.below(3) {
                let member = r.pick(&["?.a", ".a", "?.c", "?.length", ".length", "?.['b']"]);
                both(out, member);
            }
        }
        6 | 7 => {
            both(out, "(");
            expression(r, depth - 1, out);
            both(out, " ? ");
            expression(r, depth - 1, out);
            both(out, " : ");
            expression(r, depth - 1, out);
            both(out, ")");
        }
        8 | 9 => {
            both(out, "((");
            expression(r, depth - 1, out);
            let op = r.pick(&[") && (", ") || (", ") ?? (", "), ("]);
            both(out, op);
            expression(r, depth - 1, out);
            both(out, "))");
        }
        10 => {
            let op = r.pick(&["-(", "+(", "!(", "!!(", "~("]);
            both(out, op);
            expression(r, depth - 1, out);
            both(out, ")");
        }
        11 => {
            both(out, "`<${");
            expression(r, depth - 1, out);
            both(out, "}-${");
            expression(r, depth - 1, out);
            both(out, "}`");
        }
        12 | 13 => {
            const UNARY: &[&str] =
                &["abs", "ceil", "floor", "round", "trunc", "sign", "sqrt", "sin", "cos", "tan", "atan", "exp", "log"];
            let (name, count) = match r.below(3) {
                0 => (r.pick(UNARY), 1),
                1 => (r.pick(&["pow", "atan2"]), 2),
                _ => (r.pick(&["min", "max"]), r.below(4)),
            };
            both(out, &format!("Math.{name}("));
            for i in 0..count {
                both(out, if i > 0 { ", " } else { "" });
                expression(r, depth - 1, out);
            }
            both(out, ")");
        }
        14 => {
            let (value, ty) = (r.pick(&["o", "p", "p.a", "n", "u", "p.b"]), r.pick(&["T", "U"]));
            let _ = write!(out.0, "({value} as {ty})");
            let _ = write!(out.1, "$as({value}, {ty})");
        }
        _ => {
            both(out, "((");
            expression(r, depth - 1, out);
            let op = r.pick(&[
                "+", "+", "-", "*", "/", "%", "**", "<", "<=", ">", ">=", "==", "!=", "===", "!==", "+", "-", "*", "&",
                "|", "^", "<<", ">>", ">>>",
            ]);
            both(out, &format!(") {op} ("));
            expression(r, depth - 1, out);
            both(out, "))");
        }
    }
}

/// What `show` in the prelude makes of the same value.
pub fn show(value: &Value<char>) -> String {
    match value {
        Value::Undefined => "undefined undefined".into(),
        Value::Null => "null".into(),
        Value::Bool(b) => format!("boolean {b}"),
        Value::Number(n) if *n == 0.0 && n.is_sign_negative() => "number -0".into(),
        Value::Number(n) => format!("number {}", number_to_string(*n)),
        Value::String(s) => format!("string {s}"),
        Value::Object('T' | 'U') => "function".into(),
        Value::Object(o) => format!("object {o}"),
    }
}
