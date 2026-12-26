//! Compares the reference interpreter of `Native` programs to PsychoScript, on expressions made at random.

use std::fmt::Write;
use std::sync::Arc;

use dux_qml::Diagnostic;
use dux_qml::native::{Value, number_to_string, run};
use dux_qml::unit::{Bound, Tree};
use psychoscript::{Limits, Runtime};

mod expressions;
use expressions::{Choices, Env, NAMES, PRELUDE, expression, show};

fn compile(url: &str, source: &str) -> Result<Tree, Vec<Diagnostic>> {
    dux_qml::compile(url, source).map(|unit| unit.tree().expect("a unit can be read"))
}

/// How many of `count` cases to try: Miri takes a second for each.
const fn sample(count: usize) -> usize {
    if cfg!(miri) { count / 1000 } else { count }
}

/// What must come of them at least, for the comparison to mean something. Of a sample it's chance.
const fn least(count: usize) -> usize {
    if cfg!(miri) { 0 } else { count }
}

struct Random(u64);

impl Choices for Random {
    fn below(&mut self, n: usize) -> usize {
        self.next() as usize % n
    }
}

impl Random {
    fn next(&mut self) -> u64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

fn javascript(program: &str) -> Vec<String> {
    let limits = Limits { timeout_ms: Some(60_000), ..Limits::default() };
    let outcome = Runtime::make().limits(limits).execute(program);
    let json = outcome.result.unwrap_or_else(|d| panic!("{}", d.message));
    let json = json.to_json();
    json.as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_owned()).collect()
}

/// What came of comparing many cases.
#[derive(Default, Debug)]
struct Outcome {
    /// Programs that ran to their end.
    ran: usize,
    /// Of those, the ones that called something.
    called: usize,
    /// Gave up where JavaScript gives a value.
    gave_up: usize,
    /// Without a native program.
    without: usize,
}

/// Runs pairs of the value of a property in QML and a function body in JavaScript.
fn compare(cases: &[(String, String)]) -> Outcome {
    let mut outcome = Outcome::default();
    // PsychoScript limits the size of a program.
    cases.chunks(1_000).for_each(|cases| compare_some(cases, &mut outcome));
    outcome
}

fn compare_some(cases: &[(String, String)], outcome: &mut Outcome) {
    let mut program = String::from(PRELUDE);
    for (name, value) in NAMES {
        let _ = writeln!(program, "const {name} = {value};");
    }
    program.push_str("return [\n");
    for (_, js) in cases {
        let _ = writeln!(program, "attempt(() => {js}),");
    }
    program.push(']');
    let expected = javascript(&program);
    assert_eq!(expected.len(), cases.len());

    for ((qml, _), expected) in cases.iter().zip(&expected) {
        let unit = compile("Test.qml", &format!("Item {{ a: {qml}\n}}")).unwrap_or_else(|e| panic!("{qml}: {e:?}"));
        let mut calls = 0;
        let value = match &unit.objects[0].bindings[0].value {
            Bound::Script(f) => {
                let function = &unit.functions[*f as usize];
                let Some(native) = &function.native else {
                    outcome.without += 1;
                    continue;
                };
                let env = Env::new(function);
                let value = run(native, &env);
                calls = env.calls();
                value
            }
            Bound::Number(n) => Some(Ok(Value::Number(*n))),
            Bound::Bool(b) => Some(Ok(Value::Bool(*b))),
            Bound::String(s) => Some(Ok(Value::String(Arc::clone(s)))),
            Bound::Null => Some(Ok(Value::Null)),
            Bound::Undefined => Some(Ok(Value::Undefined)),
            other => panic!("{qml}: {other:?}"),
        };
        let result = match value {
            Some(Ok(value)) => show(&value),
            Some(Err(())) => "throws".into(),
            None => {
                outcome.gave_up += usize::from(!expected.starts_with("throws"));
                continue;
            }
        };
        assert_eq!(&format!("{result} {calls}"), expected, "{qml}");
        outcome.ran += 1;
        outcome.called += usize::from(calls > 0);
    }
}

#[test]
fn expressions() {
    let mut r = Random(7);
    let mut cases = Vec::new();
    for i in 0..sample(12_000) as u32 {
        let mut text = (String::new(), String::new());
        expression(&mut r, i % 5, &mut text);
        // Its own statement: `{` would start one, and `,` one more argument.
        cases.push((format!("({})", text.0), format!("({})", text.1)));
    }
    let outcome = compare(&cases);
    // Giving up is allowed, but a comparison of nothing proves nothing.
    assert!(outcome.ran > least(6_000) && outcome.without == 0, "{outcome:?}");
}

#[test]
fn blocks() {
    let mut r = Random(11);
    let mut cases = Vec::new();
    for _ in 0..sample(3_000) {
        let mut text = (String::from("{ "), String::from("{ "));
        for i in 0..r.below(3) {
            let both: &[&str] = match r.below(4) {
                0 => &[
                    "const $ = ",
                    ", $a = ",
                    ";\nif ($ === ",
                    ") return $a;\nif ($a) { let $b = $; if ($b) return ",
                    " }\n",
                ],
                1 => &["switch (", ") { case ", ": return ", "; case 1: case 'x': break; default: return ", " }\n"],
                2 => {
                    &["switch (", ") { default: case 0: { const $ = ", "; if ($) break; return ", " } case ", ": ; }\n"]
                }
                _ => &[],
            };
            for (n, piece) in both.iter().enumerate() {
                let piece = piece.replace('$', &format!("local{i}"));
                text.0.push_str(&piece);
                text.1.push_str(&piece);
                if n + 1 < both.len() {
                    expression(&mut r, 1, &mut text);
                }
            }
            let shape = r.pick(&[("if (", ") return "), ("if (", ") {} else return "), ("if (", ") ; else { return ")]);
            text.0.push_str(shape.0);
            text.1.push_str(shape.0);
            expression(&mut r, 1, &mut text);
            text.0.push_str(shape.1);
            text.1.push_str(shape.1);
            expression(&mut r, 1, &mut text);
            let end = if shape.1.contains('{') && shape.1.ends_with("{ return ") { " }\n" } else { ";\n" };
            text.0.push_str(end);
            text.1.push_str(end);
        }
        // At the end an expression alone is the value too.
        let end: &[(&str, &str)] = match r.below(4) {
            0 => &[],
            1 => &[("return ", "return ")],
            2 => &[("", "return ")],
            _ => &[("if (", "if ("), (") ", ") return "), ("; else ", "; else return ")],
        };
        for (qml, js) in end {
            text.0.push_str(qml);
            text.1.push_str(js);
            expression(&mut r, 2, &mut text);
        }
        cases.push((text.0 + " }", text.1 + " }"));
    }
    let outcome = compare(&cases);
    assert!(outcome.ran > least(1_500) && outcome.without == 0, "{outcome:?}");
}

/// Calls in all kinds of places. Most can't be native where something after them could give up; the others must call as
/// often as JavaScript does, and never give up after they did.
#[test]
fn calls() {
    let mut r = Random(5);
    // Exercise both sides of the effect boundary even in the short Miri sample.
    let mut cases: Vec<_> = ["first(1)", "first(1) + 2", "true ? 7 : first(1) + 2", "false ? 7 : first(1) + 2"]
        .into_iter()
        .map(|s| (s.to_owned(), s.to_owned()))
        .collect();
    for _ in 0..sample(12_000) {
        let mut text = (String::new(), String::new());
        let shapes: &[&[&str]] = &[
            &["o.first(", ")"],
            &["first(", ", ", ")"],
            &["(", " ? o.first(", ") : first(", "))"],
            &["(", " && o.first(", "))"],
            &["(o.first(", ") || ", ")"],
            &["!first(", ")"],
            &["o?.first(", ")"],
            &["n?.first(", ")"],
            &["u?.a.first(", ")"],
            &["(", " ?? o.fail(", "))"],
            &["o.refused(", ")"],
            &["refused(", ", ", ")"],
            &["(first(", ") + ", ")"],
            &["(", " ? first(", ") + 1 : ", ")"],
            &["{ if (", ") return ", "; return first(", ")?.x ?? 3 }"],
            &["{ if (", ") return ", "; return first(first(", ")) }"],
            &["o.first(first(", "))"],
            &["(Qt.alpha(", ") + ", ")"],
            &["Qt.alpha(o).first(", ")"],
            &["(first(", ") ? 'yes' : ", ")"],
            &["(first(", ") ? 1 : null)"],
            &["missing(", ")"],
            &["o.a.first(", ")"],
            &["n.first(", ")"],
            &["{ const v = first(", "); return v || !v }"],
            &["{ if (", ") return first(", "); return o.first(", ") }"],
            &["{ switch (", ") { case ", ": return first(", "); default: return o.fail() } }"],
            &["{ if (first(", ")) return 1; return ", " }"],
        ];
        let shape = shapes[r.below(shapes.len())];
        for (n, piece) in shape.iter().enumerate() {
            text.0.push_str(piece);
            text.1.push_str(piece);
            if n + 1 < shape.len() {
                let depth = r.below(3) as u32;
                expression(&mut r, depth, &mut text);
            }
        }
        cases.push(text);
    }
    let outcome = compare(&cases);
    assert!(outcome.called > least(3_000) && outcome.gave_up > least(2_000) && outcome.without == 0, "{outcome:?}");
}

/// Every binary operator and function on every pair of values, where random expressions may not get to.
#[test]
fn operands() {
    let operands: Vec<&str> =
        NAMES.iter().map(|(n, _)| *n).chain(["o", "p", "0.5", "-0.5", "1", "-1", "1e-7"]).collect();
    let mut cases = Vec::new();
    for a in &operands {
        for b in &operands {
            for op in [
                "+", "-", "*", "/", "%", "**", "<", "<=", ">", ">=", "==", "!=", "===", "!==", "&&", "||", "??", "&",
                "|", "^", "<<", ">>", ">>>",
            ] {
                let text = format!("(({a}) {op} ({b}))");
                cases.push((text.clone(), text));
            }
            // Qt's `hypot` rounds otherwise.
            for f in ["min", "max", "atan2", "pow"] {
                let text = format!("Math.{f}({a}, {b})");
                cases.push((text.clone(), text));
            }
        }
        for f in ["round", "sign", "trunc", "sqrt", "log", "abs"] {
            let text = format!("Math.{f}({a})");
            cases.push((text.clone(), text));
        }
    }
    let every = cases.len() / sample(cases.len());
    let cases: Vec<_> = cases.into_iter().step_by(every).collect();
    let outcome = compare(&cases);
    assert!(outcome.ran > least(6_000) && outcome.without == 0, "{outcome:?}");
}

#[test]
fn numbers() {
    let mut r = Random(3);
    let mut numbers =
        vec![1e21, 1e-6, 1e-7, 123456789012345680000.0, 0.1 + 0.2, 5e-324, f64::MAX, 4294967296.5, 0.49999999999999994];
    // Many of these are halfway between two shortest forms.
    numbers.extend((0..sample(2_000)).map(|_| (r.next() >> 11) as f64 / 64.0));
    for i in 0..sample(4_000) as i32 {
        let n = f64::from_bits(r.next());
        numbers.push(n);
        numbers.push(((r.next() % 100_000) as f64 - 50_000.0) / 10f64.powi(i % 12));
    }
    numbers.retain(|n| n.is_finite());
    for numbers in numbers.chunks(1_000) {
        let list: Vec<_> = numbers.iter().map(|n| format!("{n:e}")).collect();
        let program = format!("return [{}].map((n) => String(n) + ' ' + String(Math.round(n)))", list.join(","));
        for (n, expected) in numbers.iter().zip(javascript(&program)) {
            let rounded = dux_qml::native::round(*n);
            assert_eq!(format!("{} {}", number_to_string(*n), number_to_string(rounded)), expected);
        }
    }
}
