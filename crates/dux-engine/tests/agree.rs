//! Compiled code and the VM agree: results, effects and their order, warnings, errors with their places and stacks.
//! Each document runs with its compiled functions and without them.

#[path = "common/input.rs"]
mod input;

use input::Input;
use std::cell::RefCell;
use std::fmt::Write;
use std::rc::Rc;
use std::sync::Arc;

use dux_engine::{Engine, Error, Obj, Value};
use dux_qml::unit::Unit;

const URL: &str = "file:///Agree.qml";

/// What the functions find around them. The arrows keep the helpers of the test itself in the VM.
const AROUND: &str = r##"
    property int count: 0
    property real real: 1.5
    property string text: "ab"
    property color ink: "#80102030"
    property point at: Qt.point(3, 4)
    property rect area: Qt.rect(1, 2, 30, 40)
    property url link: "file:///x.png"
    property date when: new Date(86400000)
    property var any: ({ n: 2, deep: { list: [1, 2] } })
    property var list: [1, "two", null]
    property list<int> ints: [3, 1, 2]
    property list<QtObject> objects: [other]
    property int mirror: count * 2
    property string log
    readonly property int fixed: 4
    property QtObject other: QtObject {
        property int n: 5
        property point at: Qt.point(6, 7)
        property var any: null
        function go(x) { root.log += "go;"; return x }
        function self() { return this }
    }
    signal fired(int x)
    onFired: x => { log += "fired " + x + ";"; count += 1 }
    onMirrorChanged: log += "mirror " + mirror + ";"
    onTextChanged: { log += "text " + text + ";" }
    onAtChanged: log += "at;"
    function note(x) { log += "note;"; count++; return x }
    function fail(x) { log += "fail;"; throw new Error("no " + typeof x) }
    function typed(x: int): string { log += "typed;"; return x }
    function color(x: color): color { return x }
    function nothing(x): void { return x }
    function inVm(x) { return (() => { log += "vm;"; return x })() }
    function failsInVm(x) { return (() => { log += "vm;"; x.missing.more })() }
    function show(v) {
        const seen = v => {
            if (v === null || typeof v !== "object") return typeof v + ":" + String(v)
            if (v === root) return "root"
            if (v === other) return "other"
            if (v instanceof Error) return v.name + ":" + v.message
            let json
            try { json = JSON.stringify(v) } catch (e) { json = "!" + e.message }
            return Object.prototype.toString.call(v) + String(v) + json
        }
        return seen(v)
    }
    function clear() { log = "" }
    function state() {
        return (() => [count, real, text, ink, at, area, link, when.getTime(), mirror, other.n, other.at,
            show(any), show(list), show(ints), show(other.any), objects.length, log].join(" | "))()
    }
    function argument(i) {
        const counts = what => () => { log += what + ";"; count += 10; return 7 }
        const all = [
            undefined, null, true, 0, -2.5, 3, NaN, "", "12", "abc", [1, 2, 3], ({ n: 1, length: 2 }), root, other,
            Qt.rgba(1, 0, 0, 1), Qt.point(1, 2), Qt.rect(0, 0, 5, 6), new Date(1000), note, x => { log += "arrow;"; return x },
            ({ valueOf: counts("valueOf"), toString: counts("toString") }),
            ({ get n() { log += "get n;"; return 1 }, set n(v) { log += "set n;" } }),
            ({ get n() { throw new TypeError("getter") }, toString() { throw new RangeError("text") } }),
            list, ints, objects, ink, at, when, Symbol.iterator, Qt.resolvedUrl("y"), /b/g, new Error("given")
        ]
        return all[i % all.length]
    }
"##;

const ARGUMENTS: usize = 33;

struct Side {
    e: Engine,
    root: Obj,
    warnings: Rc<RefCell<String>>,
}

impl Side {
    fn new(unit: Unit) -> Self {
        let e = Engine::new(Input(Arc::new(unit)));
        let warnings = Rc::new(RefCell::new(String::new()));
        let told = warnings.clone();
        e.on_warning(move |w| _ = writeln!(told.borrow_mut(), "{w}"));
        let root = e.create(URL).unwrap();
        Self { e, root, warnings }
    }

    fn call(&self, name: &str, args: &[Value]) -> Result<Value, Error> {
        self.e.invoke(&self.root, name, args).unwrap_or_else(|| panic!("no {name}"))
    }

    fn text(&self, name: &str, args: &[Value]) -> String {
        self.call(name, args).map_or_else(|e| format!("!{e}"), |v| v.text().to_string())
    }

    fn run(&self, name: &str, arguments: [usize; 2]) -> String {
        self.call("clear", &[]).unwrap();
        let args = arguments.map(|i| self.call("argument", &[i.into()]).unwrap());
        let result = match self.call(name, &args) {
            Ok(v) => self.text("show", &[v]),
            Err(e) => format!("throws {e}"),
        };
        self.e.poll();
        format!("{result}\n{}\n{}", self.text("state", &[]), self.warnings.take())
    }
}

/// What a loop that is the VM's begins with.
const GROWS: &str = "let s = 'a'; for";

/// How many calls gave the same, and how many of the functions were compiled, without those in which a text grows.
fn compare(functions: &[String], calls: &[[usize; 2]]) -> (usize, usize) {
    let mut source = format!("import QtQuick\nQtObject {{ id: root{AROUND}");
    for (i, body) in functions.iter().enumerate() {
        let _ = write!(source, "\n    function f{i}(a, b) {{\n{body}\n    }}");
    }
    source.push_str("\n}\n");
    let unit = dux_qml::compile(URL, &source).unwrap_or_else(|e| panic!("{e:?}\n{source}"));
    let mut tree = unit.tree().unwrap();
    let compiled = tree.functions.iter().filter(|f| f.name.starts_with('f') && f.native.is_some());
    let counts = |i: usize| !functions[i].contains(GROWS);
    let compiled = compiled.filter(|f| f.name[1..].parse().is_ok_and(counts)).count();
    tree.functions.iter_mut().for_each(|f| f.native = None);
    let mut ran = 0;
    let mut failed = Vec::new();
    for (i, body) in functions.iter().enumerate() {
        let sides = [Side::new(dux_qml::compile(URL, &source).unwrap()), Side::new(Unit::from(&tree))];
        let name = format!("f{i}");
        for &arguments in calls {
            let [with, without] = [0, 1].map(|s| sides[s].run(&name, arguments));
            ran += 1;
            if with != without {
                failed.push(format!("{arguments:?} for\n{body}\n   compiled: {with:?}\n         VM: {without:?}"));
                break;
            }
        }
        for s in sides {
            s.root.destroy();
            s.e.shut_down();
        }
    }
    assert!(failed.is_empty(), "{} differ:\n{}", failed.len(), failed.join("\n"));
    (ran, compiled)
}

fn all_pairs(step: usize) -> Vec<[usize; 2]> {
    (0..ARGUMENTS).map(|i| [i, (i * step + 9) % ARGUMENTS]).collect()
}

#[test]
#[cfg_attr(miri, ignore = "thousands of engines")]
fn after_an_effect_only_the_operation_at_hand_is_left_to_the_vm() {
    let bodies = [
        // Each kind of operation after an effect, with all kinds of operands.
        "note(1); return a + b",
        "note(1); return [a - b, a * b, a / b, a % b, -a, +b]",
        "note(1); return [a < b, a <= b, a > b, a >= b]",
        "note(1); return [a == b, a != b, a === b, a !== b, !a, !!b]",
        "note(1); return [a === 0, a !== null, note(a) === true, note(b) !== 'ab', a + b === 1]",
        "note(1); return [a & b, a | b, a ^ b, a << b, a >> b, a >>> b]",
        "note(1); return a.n",
        "note(1); return a?.n?.m",
        "note(1); return a[b]",
        "note(1); return a.length + b.length",
        "note(1); return a.toString()",
        "note(1); return a(b)",
        "note(1); return a.go(b)",
        "note(1); return a.missing(note(2))",
        "note(1); return [typeof a, typeof b, typeof missing, void a]",
        "note(1); return Math.max(a, b)",
        "note(1); return Math.round(a) + Math.pow(a, b)",
        "note(1); a.n = b; return a.n",
        "note(1); a[b] = 5; return a[b]",
        "note(1); return `${a}-${b}`",
        "note(1); return a as QtObject",
        "note(1); return new Date(a)",
        "note(1); return new a(b)",
        "note(1); throw a",
        "note(1); return missing",
        "note(1); return missing(1)",
        "note(1); missing = 1",
        "note(1); fixed = 5",
        "note(1); root.fixed = 5; return 1",
        "note(1); count = a; return count",
        "note(1); return root.count = a",
        "note(1); text = a; real = b; return text + real",
        "note(1); ink = a; at = b; return ink",
        "note(1); return ({ a, b, c: a, 'd': note(b) })",
        "note(1); return typed(a) + b",
        "note(1); return color(a)",
        "note(1); return nothing(a)",
        "note(1); return inVm(a)",
        "note(1); return failsInVm(a)",
        "note(1); fired(a); return root.fired(b)",
        "note(1); fired(a, b)",
        "note(1); return a.indexOf(b)",
        "note(1); return a ? b : note(3)",
        "note(1); return (a || b) ?? (a && b)",
        "let x = a; note(1); x += b; x++; return x",
        "note(1); return [count++, ++count, count--, root.count, --root.count]",
        "note(1); list.push(a === list ? 0 : a); list = list; return list.length",
        "note(1); ints = a; return ints",
        "note(1); any = a; return any",
        "return a.setTime(b) + a.getTime()",
        "return when.setTime(5) + when.getTime()",
        "at.x = 9; return at.x + other.at.x",
        "const p = at; at = Qt.point(8, 9); return [p.x, at.x, p == at]",
        "const p = at; p.x = 20; return [p, at]",
        "const c = ink; ink = 'red'; return [c, ink, c == ink, c === ink]",
        "const r = area; r.width = note(3); return [r.width, area.width]",
        "const l = ints; l[1] = 8; ints = [7]; return [l, ints, l === l, l == ints]",
        "const l = list; l[1] = a === list ? 0 : a; return [l, list, l === list]",
        "const d = when; when = new Date(5); return [d.getTime(), when.getTime()]",
        "const p = other.at; other.at = Qt.point(1, 1); return p.x + other.at.y",
        // Errors.
        "try { a.n.m } catch (e) { log += e.message; return [e.name, e.lineNumber, e.stack] }",
        "try { note(1); a.n.m } catch (e) { return [e.name, e.message, e.lineNumber, e.stack] }",
        "try { fail(a) } catch (e) { return [e.message, e.lineNumber, e.stack] }",
        "try { failsInVm(a) } catch (e) { return [e.message, e.lineNumber, e.stack] }",
        "try { note(1); throw a } catch (e) { return e }",
        "try { throw b } catch { return 4 }",
        "try { a.go(b); a() } catch (e) { try { b.x.y } catch (f) { return [String(e), String(f)] } }",
        "try { try { fail(1) } catch (e) { note(2); throw e } } catch (e) { return [count, e.message, e.stack] }",
        "for (let i = 0; i < 3; i++) { try { if (i == 1) continue; if (i == 2) break; fail(i) } catch (e) { note(i) } }
         return count",
        "for (let i = 0; i < 3; i++) { try { a.n.m = i } catch (e) { log += e.message + ';' } }\n a.n.m",
        "try { return a.n.m } catch (e) { return note(2) }",
        "fail(a)",
        "note(1); return\n fail(a)",
        "count = 5; note(\n a.n.m)",
        // Control flow and variables.
        "let n = 0; while (n < 5) { if (n == 3) break; n++; note(n) } return n",
        "let n = 0; do { n++; if (n % 2) continue; note(n) } while (n < 5); return [n, count]",
        "let s = ''; for (let i = 0, j = 5; i < j; i++, j--) { s += i; for (let k = 0; k < i; k++) { if (k) break; s += k } } return s",
        "var x; if (a) { var x = b } else { x = 1 } return x",
        "let x = 1; { let y = x + 1; x = y } switch (a) { case 0: return 'zero'; case '12': x = 5; break; default: x = 7 } return x",
        "a = b; b = note(a); return [a, b]",
        "const x = (a, b); return (note(1), x)",
        "let x = 1, y = x; x = y = 4; return x * 10 + y",
        "let x = [1, 2]; let y = x; y[0] = a; x.push(b); return [x, y.length]",
        "let x = 'a'; x += x + 1; x -= 1; return [x, x === x]",
        "return /b/.test(a) ? 'abab'.replace(/b/g, 'c') : /(\\d)/.exec(b)",
        "return [a?.length, a?.toString, b?.n]",
        // Where a value goes can call code.
        "other.any = a; other.n = b; return [other.any, other.n]",
        "count = count + 1; count = count + 1; return [mirror, log]",
        "objects[0].n = note(8); return objects[0].n + objects.length",
        "return a.go(a.n) + other.go(other).go(3)",
        "return [other.self() === root, other.self() === other]",
        "return note(note(a) === note(b) ? note(1) : fail(2))",
    ];
    let bodies: Vec<String> = bodies.iter().map(|b| (*b).to_owned()).collect();
    let (_, compiled) = compare(&bodies, &all_pairs(5));
    // A loop is the VM's unless it only reads and calls functions by name.
    let loops = bodies.iter().filter(|b| b.contains("for (") || b.contains("while (")).count();
    assert!(compiled + loops > bodies.len(), "{compiled} of {}, {loops} loops", bodies.len());
}

#[test]
fn a_text_is_added_to_as_it_was_before_the_right_side() {
    let source =
        "import QtQml\nQtObject { function f() { let s = 'a'; for (let i = 0; i < 2; i++) s += (s = 'b'); return s } }";
    let side = Side::new(dux_qml::compile(URL, source).unwrap());
    assert_eq!(side.text("f", &[]), "abb");
}

struct Random(u64);

impl Random {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 32) as usize % n
    }

    fn pick(&mut self, choices: &[&str]) -> String {
        choices[self.next(choices.len())].to_owned()
    }

    fn expression(&mut self, depth: usize) -> String {
        if depth == 0 || self.next(6) == 0 {
            return self.pick(&[
                "a",
                "b",
                "x",
                "y",
                "x",
                "y",
                "0",
                "2.5",
                "'q'",
                "'7'",
                "null",
                "undefined",
                "true",
                "count",
                "root.count",
                "text",
                "ink",
                "ink.r",
                "at",
                "at.x",
                "area",
                "list",
                "list[1]",
                "ints",
                "ints[0]",
                "any",
                "any.n",
                "other",
                "other.n",
                "other.at",
                "other.at.y",
                "when",
                "fixed",
                "mirror",
                "link",
                "objects",
                "objects[0]",
                "Qt.AlignLeft",
            ]);
        }
        let e = self.expression(depth - 1);
        let n = self.next(depth);
        let f = self.expression(n);
        match self.next(44) {
            0..8 => {
                let op = self.pick(&[
                    "+", "-", "*", "/", "%", "<", "<=", ">", ">=", "==", "!=", "===", "!==", "&&", "||", "&", "|", "^",
                    "<<", ">>", ">>>",
                ]);
                format!("({e} {op} {f})")
            }
            8 => format!("({e} ?? {f})"),
            9 => format!("({e} ? {f} : x)"),
            10..13 => format!("note({e})"),
            13 => format!("root.note({e})"),
            14 => format!("other.go({e})"),
            15 => format!("typed({e})"),
            16 => format!("color({e})"),
            17 => format!("inVm({e})"),
            18 => format!("fail({e})"),
            19 => format!("({e}).n"),
            20 => format!("({e})?.n"),
            21 => format!("({e}).length"),
            22 => format!("({e})[{f}]"),
            23 => format!("[{e}, {f}]"),
            24 => format!("({{ n: {e}, k: {f} }})"),
            25 => format!("(typeof {e})"),
            26 => format!("(- {e})"),
            27 => format!("(!{e})"),
            28 => format!("(x = {e})"),
            29 => format!("(count = {e})"),
            30 => format!("(root.text = {e})"),
            31 => format!("(at.x = {e})"),
            32 => self.pick(&["count++", "++count", "x++", "--y", "(count += 2)", "(x -= 1)", "(text += 'z')"]),
            33 => format!("`{{${{{e}}}}}`"),
            34 => format!("Math.max({e}, {f})"),
            35 => format!("Number({e})"),
            36 => format!("String({e})"),
            37 => format!("({e}).toString()"),
            38 => format!("(ink = {e})"),
            39 => format!("a({e})"),
            40 => format!("({e} as QtObject)"),
            41 => format!("/[a-c]/.test({e})"),
            42 => format!("nothing({e})"),
            _ => format!("fired({e})"),
        }
    }

    fn statement(&mut self, depth: usize) -> String {
        let e = self.expression(3);
        if depth == 0 {
            return format!("{e}; ");
        }
        let one = self.statement(depth - 1);
        match self.next(15) {
            0 => format!("x = {e}; "),
            1 => format!("y = {e}; "),
            2 => format!("any = {e}; "),
            3 => format!("list[{}] = String({e}); ", self.next(4)),
            4 => format!("any.n = {e}; "),
            5 => format!("if ({e}) {{ {one} }} else {{ {} }} ", self.statement(depth - 1)),
            6 | 7 => {
                let f = self.expression(1);
                format!("switch ({e}) {{ case {f}: {one} break; default: {} }} ", self.statement(depth - 1))
            }
            8 | 9 => format!(
                "try {{ {one} }} catch (e) {{ log += e + e?.lineNumber + e?.stack + ';'; {} }} ",
                self.statement(depth - 1)
            ),
            10 => format!("return {e}; "),
            11 => format!("{{ let x = {e}; {one} }} "),
            12 => format!("if ({}) throw {e}; ", self.expression(1)),
            13 => format!("{{ {GROWS} (let i = 0; i < 3; i++) {{ s += {e}; {one} }} x = s }} "),
            _ => format!("{one}\n{}", self.statement(depth - 1)),
        }
    }
}

#[test]
#[cfg_attr(miri, ignore = "thousands of engines")]
fn generated_functions_agree() {
    let seeds = std::env::var("DUX_AGREE_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(150);
    let first = std::env::var("DUX_AGREE_FIRST").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
    let (mut compiled, mut all) = (0, 0);
    for seed in first..first + seeds {
        let mut r = Random(seed * 7919 + 1);
        let bodies: Vec<String> = (0..8)
            .map(|_| {
                let statements: String = (0..r.next(4) + 1).map(|_| r.statement(2)).collect();
                format!("        let x = a, y = 1; {statements}\n        return [x, y]")
            })
            .collect();
        let calls: Vec<_> = (0..6).map(|_| [r.next(ARGUMENTS), r.next(ARGUMENTS)]).collect();
        compiled += compare(&bodies, &calls).1;
        all += bodies.iter().filter(|b| !b.contains(GROWS)).count();
    }
    assert!(compiled * 10 > all * 6, "{compiled} of {all} are compiled");
}

#[test]
fn malformed_control_flow_does_not_repeat_effects() {
    use dux_qml::unit::Op;

    let source = "import QtQml\nQtObject { property int sum: 0; function f(x) { return x ? 7 : 9 } function g(n) { for (let i = 0; i < n; i++) sum += i; return sum } function h(x) { sum += 1; return x ? sum : 9 } }";
    let good = dux_qml::compile(URL, source).unwrap();
    let damage = |name: &str, self_jump: bool| {
        let function = (0..good.function_count() as u32).find(|i| good.outline(*i).unwrap().name == name).unwrap();
        let ops = good.ops(function).unwrap();
        let (index, op) = ops.iter().enumerate().find(|(_, op)| matches!(op, Op::Jump(_) | Op::Counted(..))).unwrap();
        let mut bytes = good.bytes().to_vec();
        let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        let size = |at: usize| word(4 * at);
        let programs = 48 + 8 * (size(0) + size(1)) + 12 * (size(2) + size(3) + 1 + size(4));
        let first = word(programs + good.program(function).unwrap() as usize * 8);
        let at = 48 + (first + index) * 8;
        let encoded = u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
        let bad = match op {
            Op::Jump(_) => encoded & u64::from(u32::MAX) | if self_jump { (index as u64) << 32 } else { 0 },
            Op::Counted(..) => encoded & !0xffff_ff00 | ((ops.len() as u64 + 1) << 8),
            _ => unreachable!(),
        };
        bytes[at..at + 8].copy_from_slice(&bad.to_le_bytes());
        let unit = Unit::open(Arc::new(bytes), 0).unwrap();
        assert!(unit.check_programs().is_none());
        unit
    };
    for self_jump in [false, true] {
        let side = Side::new(damage("f", self_jump));
        assert_eq!(side.text("f", &[true.into()]), "7");
        assert_eq!(side.text("f", &[false.into()]), "9");
        let side = Side::new(damage("h", self_jump));
        assert!(side.call("h", &[true.into()]).is_err());
        assert_eq!(&*side.root.get_named("sum").unwrap().text(), "1");
    }
    let side = Side::new(damage("g", false));
    assert_eq!(side.text("g", &[3.into()]), "3");
}
