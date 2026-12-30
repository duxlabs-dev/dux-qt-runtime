//! What becomes of a file before it is compiled: `//@ if` blocks, and singletons written as `.qml.json`.
//!
//! Ported from src/core/scan.cpp and src/core/scanenv.cpp of dux-qt-runtime (LGPL-3.0-only).

use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use dux_engine::{Engine, Error, Source, Value, class};
use dux_qml::unit::{Pos, Unit};
use dux_services::debuginfo::has_version;
use dux_services::env::Env;
use dux_shell::QT_VERSION;

/// Whether a file has blocks to evaluate, which only the main thread can do.
pub fn has_conditions(text: &str) -> bool {
    text.contains("//@ if ") || text.contains("//@ endif")
}

/// What the compiler reads in place of the text of a file.
pub fn prepare<'a>(url: &str, text: &'a str, json: bool, env: &Env) -> Result<Cow<'a, str>, Vec<Error>> {
    if json { json_document(url, text).map(Into::into) } else { mask(url, text, env) }
}

/// Comments out the blocks whose condition doesn't hold. Lines keep their numbers.
fn mask<'a>(url: &str, text: &'a str, env: &Env) -> Result<Cow<'a, str>, Vec<Error>> {
    if !has_conditions(text) {
        return Ok(text.into());
    }
    let mut errors = Vec::new();
    let mut out = String::with_capacity(text.len());
    // Whether each block around the line hides it.
    let mut blocks: Vec<bool> = Vec::new();
    let mut last = 0;
    for (i, line) in text.lines().enumerate() {
        last = i as u32 + 1;
        let mut fail =
            |message: String| errors.push(Error::new(message).at(&url.into(), Pos { line: last, column: 0 }));
        let hidden = blocks.last().copied().unwrap_or(false);
        let trimmed = line.trim();
        let mut masked = hidden;
        if let Some(code) = trimmed.strip_prefix("//@ if ") {
            let holds = condition(code, env).unwrap_or_else(|message| {
                fail(message);
                false
            });
            blocks.push(hidden || !holds);
        } else if trimmed.starts_with("//@ endif") {
            if blocks.pop().is_none() {
                fail("endif without matching if".into());
            }
            masked = blocks.last().copied().unwrap_or(false);
        }
        if masked {
            out.push_str("// MASKED: ");
        }
        out.push_str(line);
        out.push('\n');
    }
    if !blocks.is_empty() {
        errors.push(Error::new("unclosed preprocessor if block").at(&url.into(), Pos { line: last, column: 0 }));
    }
    if errors.is_empty() { Ok(out.into()) } else { Err(errors) }
}

class! {
    CONDITIONS "Conditions": dux_engine::builtin::QT_OBJECT, mod conditions {
        methods {
            "hasVersion" => |o, a| {
                let features = a.get(2).map(|v| texts(o.engine(), v)).unwrap_or_default();
                let features: Vec<&str> = features.iter().map(|f| &**f).collect();
                Ok(Value::Bool(has_version(int(a, 0), int(a, 1), &features)))
            };
            "hasQtVersion" => |_, a| Ok(Value::Bool(QT_VERSION >= (int(a, 0), int(a, 1))));
            "env" => |o, a| Ok(Value::str(variable(o.engine(), a).unwrap_or_default()));
            "isEnvSet" => |o, a| Ok(Value::Bool(variable(o.engine(), a).is_some()));
        }
    }
}

fn int(a: &[Value], i: usize) -> i32 {
    a.get(i).map_or(0, |v| v.number() as i32)
}

fn texts(e: &Engine, list: &Value) -> Vec<Rc<str>> {
    match list {
        Value::Js(list) => e.js().entries(list).iter().map(|(_, v)| v.text()).collect(),
        Value::Array(list) => list.iter().map(Value::text).collect(),
        _ => Vec::new(),
    }
}

fn variable(e: &Engine, a: &[Value]) -> Option<String> {
    e.provided::<Env>()?.get(&a.first()?.text()).map(str::to_owned)
}

struct Condition(String);

impl Source for Condition {
    fn unit(&self, url: &str) -> Result<Arc<Unit>, Vec<Error>> {
        let text = format!("import Conditions\nConditions {{ readonly property var result: ({}) }}", self.0);
        dux_qml::compile(url, &text).map(Arc::new).map_err(|all| all.into_iter().map(Error::from).collect())
    }
}

fn condition(code: &str, env: &Env) -> Result<bool, String> {
    let e = Engine::new(Condition(code.to_owned()));
    e.register("Conditions", &[], &[("Conditions", &CONDITIONS)]);
    e.provide(Rc::new(env.clone()));
    let failure = Rc::new(RefCell::new(None));
    let seen = failure.clone();
    e.on_warning(move |w| *seen.borrow_mut() = Some(w.message.clone()));
    let evaluating = |message: &str| format!("Evaluating if: {message}");
    let result = e.create("condition:/if.qml").map(|made| {
        let result = made.get_named("result");
        made.destroy();
        result
    });
    e.shut_down();
    let result = result.map_err(|all| evaluating(&all[0].message))?;
    if let Some(message) = failure.take() {
        return Err(evaluating(&message));
    }
    match result {
        Some(Value::Bool(holds)) => Ok(holds),
        other => Err(format!("If expression \"{}\" is not a boolean", other.unwrap_or_default())),
    }
}

/// The document of a `.qml.json` file: a singleton with a constant property for each key.
fn json_document(url: &str, text: &str) -> Result<String, Vec<Error>> {
    let mut json: serde_json::Value = serde_json::from_str(text).map_err(|e| {
        let pos = Pos { line: e.line() as u32, column: e.column() as u32 };
        vec![Error::new(format!("Failed to parse qml.json file: {e}")).at(&url.into(), pos)]
    })?;
    // Keep the generated properties in key order even when another crate enables preserve_order.
    json.sort_all_objects();
    Ok(format!("pragma Singleton\nimport QtQuick as Q\n\n{}", json_expression(&json, 0).1))
}

/// The type and the source text of a JSON value.
fn json_expression(json: &serde_json::Value, indent: usize) -> (&'static str, String) {
    use serde_json::Value as J;
    match json {
        J::Object(fields) => {
            let inner = " ".repeat(indent + 2);
            let mut out = "Q.QtObject {\n".to_owned();
            for (name, value) in fields {
                let (ty, text) = json_expression(value, indent + 2);
                out += &format!("{inner}readonly property {ty} {name}: {text};\n");
            }
            ("Q.QtObject", out + &" ".repeat(indent) + "}")
        }
        J::Array(_) => ("var", json.to_string()),
        J::String(s) => {
            let digits = s.strip_prefix('#').unwrap_or("");
            let color = matches!(digits.len(), 3 | 6 | 8) && digits.bytes().all(|b| b.is_ascii_hexdigit());
            (if color { "Q.color" } else { "string" }, json.to_string())
        }
        J::Number(n) => match n.as_f64().unwrap_or(0.0) {
            whole if whole.fract() == 0.0 => ("int", (whole as i32).to_string()),
            real => ("real", real.to_string()),
        },
        J::Bool(b) => ("bool", b.to_string()),
        J::Null => ("var", "null".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    thread_local!(static GONE: Cell<u32> = const { Cell::new(0) });

    impl Drop for Condition {
        fn drop(&mut self) {
            GONE.set(GONE.get() + 1);
        }
    }

    fn masked(text: &str) -> Result<String, Vec<String>> {
        let env = Env::from_iter([("SET", "yes")]);
        mask("file:///a.qml", text, &env)
            .map(Cow::into_owned)
            .map_err(|all| all.iter().map(|e| format!("{}: {}", e.line, e.message)).collect())
    }

    #[test]
    fn blocks_are_hidden_unless_their_condition_holds() {
        let text = "a\n//@ if env(\"SET\") == \"yes\" && hasVersion(0, 4)\nb\n//@ endif\n\
                    //@ if isEnvSet(\"UNSET\") || hasVersion(9, 0)\nc\n//@ if true\nd\n//@ endif\n//@ endif\ne\n";
        let want = "a\n//@ if env(\"SET\") == \"yes\" && hasVersion(0, 4)\nb\n//@ endif\n\
                    //@ if isEnvSet(\"UNSET\") || hasVersion(9, 0)\n// MASKED: c\n// MASKED: //@ if true\n\
                    // MASKED: d\n// MASKED: //@ endif\n//@ endif\ne\n";
        assert_eq!(masked(text).as_deref(), Ok(want));
    }

    #[test]
    fn features_count_for_the_version_they_come_with() {
        assert!(masked("//@ if hasVersion(0, 4, [\"icon-color\"])\nb\n//@ endif\n").unwrap().contains("\nb"));
        assert!(masked("//@ if hasVersion(0, 4, [\"nope\"])\nb\n//@ endif\n").unwrap().contains(": b"));
    }

    #[test]
    fn mistakes_have_a_line() {
        assert_eq!(masked("//@ endif\n"), Err(vec!["1: endif without matching if".into()]));
        let all = masked("\n//@ if 1\n//@ if nope\n").unwrap_err();
        assert_eq!(all[0], "2: If expression \"1\" is not a boolean");
        assert!(all[1].starts_with("3: Evaluating if: ") && all[1].contains("nope"), "{all:?}");
        assert_eq!(all[2], "3: unclosed preprocessor if block");
    }

    #[test]
    fn an_engine_goes_with_its_condition() {
        for (count, code) in ["true", "nope", "("].into_iter().enumerate() {
            _ = masked(&format!("//@ if {code}\n//@ endif\n"));
            assert_eq!(GONE.get(), count as u32 + 1, "{code}");
        }
    }

    #[test]
    fn json_becomes_a_singleton() {
        let made = json_document("file:///A.qml", r##"{"b": {"d": "#x\n", "c": "#fff"}, "a": 1.5, "l": [1], "n": 2}"##);
        let want = "pragma Singleton\nimport QtQuick as Q\n\nQ.QtObject {\n  readonly property real a: 1.5;\n  \
                    readonly property Q.QtObject b: Q.QtObject {\n    readonly property Q.color c: \"#fff\";\n    \
                    readonly property string d: \"#x\\n\";\n  };\n  readonly property var l: [1];\n  \
                    readonly property int n: 2;\n}";
        assert_eq!(made.as_deref(), Ok(want));
        assert!(dux_qml::compile("file:///A.qml", want).is_ok());
    }
}
