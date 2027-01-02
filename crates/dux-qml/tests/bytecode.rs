//! Runs the bytecode of units in PsychoScript, with free names looked up by slot in an object.

use dux_qml::Diagnostic;
use dux_qml::unit::Tree;
use psychoscript::{
    CompiledFunctions, HostCtx, LiveSession, LoadedSet, ProgramOptions, Root, Runtime, ScopeHost, SharedBytes, Val,
};

fn compile(url: &str, source: &str) -> Result<Tree, Vec<Diagnostic>> {
    dux_qml::compile(url, source).map(|unit| unit.tree().expect("a unit can be read"))
}

const SCOPE: u64 = 77;

struct Scope {
    names: Vec<String>,
    env: Root,
}

impl ScopeHost for Scope {
    fn scope_get<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        unit: u32,
        scope: u64,
        slot: u32,
        _: bool,
    ) -> Result<Val<'a>, Val<'a>> {
        assert_eq!((unit, scope), (5, SCOPE));
        let name = &self.names[slot as usize];
        let env = ctx.get_root(self.env).unwrap();
        let value = ctx.get(env, name)?;
        if value.is_undefined() && name != "undefined" {
            return Err(ctx.error(&format!("{name} is not defined")));
        }
        Ok(value)
    }

    fn scope_set<'a>(&self, ctx: &mut HostCtx<'a>, _: u32, _: u64, slot: u32, value: Val<'a>) -> Result<(), Val<'a>> {
        let env = ctx.get_root(self.env).unwrap();
        ctx.set(env, &self.names[slot as usize], value)
    }
}

/// What the names in the tests are.
const ENV: &str = "class T {}; class U {};\n\
    return { T, U, Q: { T }, $as: (v, t) => v instanceof t ? v : null, Math, Object, log: [], x: 1, y: 2, o: { x: 3 },\n\
    t: new T(), f: (...a) => a.length, yes: true, no: false, setTimeout: undefined,\n\
    show: (v) => typeof v === 'function' ? 'function' : JSON.stringify(v) ?? 'undefined' };";

struct Loaded {
    session: LiveSession,
    set: LoadedSet,
    env: Root,
}

fn load(unit: &Tree) -> Loaded {
    let set = CompiledFunctions::from_shared_bytes(&unit.code.to_vec().into()).unwrap();
    let declared = unit.functions.iter().filter(|f| f.kind == dux_qml::unit::FunctionKind::Declared);
    assert_eq!(set.len(), unit.functions.len() - declared.count());
    let names: Vec<_> = unit.functions.iter().flat_map(|f| f.free.iter().map(|f| f.name.to_string())).collect();
    assert_eq!(names.len(), unit.first_slot(unit.functions.len()));
    let mut session = Runtime::make().live_session("undefined;", &ProgramOptions::new()).unwrap();
    let (set, env) = session
        .enter(|ctx| {
            let env = ctx.eval_module(ENV, "env.js").unwrap();
            let env = ctx.root(env).unwrap();
            ctx.set_scope_host(Scope { names, env }).unwrap();
            (ctx.load_functions(&set, 5).unwrap(), env)
        })
        .unwrap();
    Loaded { session, set, env }
}

impl Loaded {
    /// The result as JSON, or `error line:column message`. `this` is the `o` of the environment.
    fn call(&mut self, function: usize, args: &[f64]) -> String {
        let (set, env) = (&self.set, self.env);
        self.session
            .enter(|ctx| {
                let env = ctx.get_root(env).unwrap();
                let this = ctx.get(env, "o").unwrap();
                let args: Vec<_> = args.iter().map(|n| Val::num(*n)).collect();
                match ctx.call_function(set, function, SCOPE, this, &args) {
                    Ok(value) => show(ctx, env, value),
                    Err(error) => {
                        let info = ctx.error_info(error);
                        assert_eq!(info.file, "Test.qml");
                        format!("error {}:{} {}", info.line, info.column, info.message)
                    }
                }
            })
            .unwrap()
    }

    fn env(&mut self, name: &str) -> String {
        let env = self.env;
        self.session
            .enter(|ctx| {
                let env = ctx.get_root(env).unwrap();
                let value = ctx.get(env, name).unwrap();
                show(ctx, env, value)
            })
            .unwrap()
    }
}

fn show<'a>(ctx: &mut HostCtx<'a>, env: Val<'a>, value: Val<'a>) -> String {
    let show = ctx.get(env, "show").unwrap();
    let text = ctx.call(show, Val::undefined(), &[value]).unwrap();
    ctx.text(text).unwrap().to_string()
}

#[test]
fn shared_code_keeps_unicode_source_after_the_unit_is_gone() {
    let text = "Item { property string s: (function café() { return 'λ' }).toString() + 'λ' }";
    let unit = compile("Test.qml", text).unwrap();
    let shared = CompiledFunctions::from_shared_bytes(&SharedBytes::from(unit.code.to_vec())).unwrap();
    assert_eq!(shared.to_bytes().as_slice(), &*unit.code);
    let mut damaged = unit.code.to_vec();
    damaged[32] ^= 1;
    assert!(CompiledFunctions::from_bytes(&damaged).is_err());
    // The cache checks the sum of an entry, so what shares its bytes looks at the frame only.
    damaged.truncate(damaged.len() - 1);
    assert!(CompiledFunctions::from_shared_bytes(&damaged.into()).is_err());
    let mut loaded = load(&unit);
    drop((unit, shared));
    assert_eq!(loaded.call(0, &[]), r#""function café() { [native code] }λ""#);
}

#[test]
fn packed_code_keeps_the_original_unicode_text_and_error_positions() {
    let source = format!(
        "// {}\nItem {{\nproperty string s: (function café() {{ return 'λ' }}).toString() + 'λ'\nproperty int n: absent.x\n}}",
        "多い".repeat(300)
    );
    let mut unit = compile("Test.qml", &source).unwrap();
    let error = load(&unit).call(1, &[]);
    assert!(error.starts_with("error 4:"), "{error}");
    let bytes = CompiledFunctions::pack(&unit.code).unwrap().unwrap();
    assert!(bytes.len() < unit.code.len());
    assert_eq!(bytes, CompiledFunctions::pack(&unit.code).unwrap().unwrap());
    assert!(CompiledFunctions::pack(&bytes).unwrap().is_none());
    assert_eq!(CompiledFunctions::from_bytes(&bytes).unwrap().len(), 2);
    assert!(CompiledFunctions::from_bytes(&bytes[..bytes.len() - 1]).is_err());
    unit.code = bytes.into();
    let mut loaded = load(&unit);
    drop(unit);
    assert_eq!(loaded.call(0, &[]), r#""function café() { [native code] }λ""#);
    assert_eq!(loaded.call(1, &[]), error);
}

fn item(members: &str) -> Loaded {
    let source = format!("Item {{ {members}\n}}");
    load(&compile("Test.qml", &source).unwrap_or_else(|e| panic!("{source}\n{e:#?}")))
}

fn check(cases: &[(&str, &str)]) {
    // Each starts an engine, a minute's work for Miri.
    for (source, expected) in cases.iter().step_by(if cfg!(miri) { 9 } else { 1 }) {
        assert_eq!(item(source).call(0, &[10.0, 20.0]), *expected, "{source}");
    }
}

#[test]
fn values() {
    check(&[
        ("a: x + y", "3"),
        ("a: x + // one\n y // two", "3"),
        ("a: this.x", "3"),
        ("a: (() => this.x)()", "3"),
        ("a: { return x; }", "1"),
        ("a: { const [p, q = 5] = [y]; return p + q }", "7"),
        ("a: { 'x': 5 }", "{\"x\":5}"),
        ("a: [x, y]", "[1,2]"),
        ("a: function () { return 1 }", "function"),
        ("a: t as T", "{}"),
        ("a: (t as U) === null", "true"),
        ("a: ((t as Q.T) as T) !== null && (o as T)?.x === undefined", "true"),
        ("a: typeof nothing", "\"undefined\""),
        ("a: { x = 8; y += 2; return [x, y] }", "[8,4]"),
        ("a: 'one\ntwo' + x", "\"one\\ntwo1\""),
        ("a: { var $value = 3; $value + 1 }", "4"),
    ]);
}

/// Recorded from Qt 6.12, but for the value of a `break` in an `if`.
#[test]
fn completion_values() {
    check(&[
        ("a: { x }", "1"),
        ("a: { x; }", "1"),
        ("a: { x // }\n }", "1"),
        ("a: { }", "undefined"),
        ("a: { var z = 3; z + 1 }", "4"),
        ("a: if (yes) 5; else 6", "5"),
        ("a: if (no) 5\nelse 6", "6"),
        ("a: { if (no) 1; else if (yes) 2; else 3 }", "2"),
        ("a: { 7; if (no) return 1; }", "undefined"),
        ("a: { 7; if (yes) return 1; }", "1"),
        ("a: { x; var z = 2; }", "1"),
        ("a: { x; ; }", "1"),
        ("a: { x; if (yes) {} }", "undefined"),
        ("a: { x; {} }", "1"),
        ("a: { x; { y; var z; } }", "2"),
        ("a: { x; while (no) 3; }", "undefined"),
        ("a: { x; for (var i = 0; i < 3; i++) { i } }", "2"),
        ("a: { x; for (var i = 0; i < 3; i++) { if (i == 1) i } }", "undefined"),
        ("a: { x; do { y; break; } while (no) }", "2"),
        ("a: { x; try { y } finally { 3 } }", "2"),
        ("a: { x; try { y; throw 5 } catch (e) { 4 } finally { 3 } }", "4"),
        ("a: { x; try { } catch (e) { } }", "undefined"),
        ("a: { x; switch (y) { } }", "undefined"),
        ("a: { x; switch (y) { case 2: 5; break; default: 6 } }", "5"),
        ("a: { x; switch (y) { case 2: 5; case 3: 6 } }", "6"),
        ("a: switch (y) { case 2: 'two' }", "\"two\""),
        ("a: { x; function g() { 3 } }", "1"),
        ("a: { x; b: 4 }", "4"),
        ("a: { x; b: for (;;) { 5; break b } }", "5"),
        ("a: { b: for (var i = 0; i < 3; i++) { for (;;) { i; continue b } } }", "2"),
        ("a: { x; for (var k in { p: 1 }) k }", "\"p\""),
        ("a: { x; for (var k of []) k }", "undefined"),
        ("a: { var g = () => { 3 }; g() }", "undefined"),
        ("a: { x++\n(y) }", "2"),
        ("a: { x; (t as U) }", "null"),
    ]);
}

#[test]
fn handlers() {
    let mut on = item(
        "onA: x = p\nonB: { y = arguments[1] }\nonC: function (p, q) { x = q; return this.x }\nonD: (p, q) => { x = q; return this.x }\nonE: (p) => p + this.x\nonF: p => ({ p })\nonG: o.x",
    );
    assert_eq!(on.call(0, &[]), "error 1:17 p is not defined");
    assert_eq!((on.call(1, &[1.0, 9.0]), on.env("y")), ("undefined".into(), "9".into()));
    assert_eq!((on.call(2, &[1.0, 7.0]), on.env("x")), ("3".into(), "7".into()));
    assert_eq!((on.call(3, &[1.0, 6.0]), on.env("x")), ("3".into(), "6".into()));
    assert_eq!(on.call(4, &[4.0]), "7");
    assert_eq!(on.call(5, &[4.0]), "{\"p\":4}");
    // It might be the binding of a property with such a name.
    assert_eq!(on.call(6, &[]), "3");
}

#[test]
fn methods() {
    let mut m = item(
        "function g(a: int, b = 4): list<int> { return [a, b, f(1, 2, 3)] }\n\
         function* gen() { yield 1 }\nfunction h(p: int, ...rest) { return typeof h + rest.length }\n\
         function k(p) { let l: int = p; return ((q: int): int => q as T)(l) }",
    );
    assert_eq!(m.call(0, &[1.0]), "[1,4,3]");
    assert_eq!(m.call(2, &[1.0, 2.0, 3.0]), "\"undefined2\"", "its name is looked up outside");
    assert_eq!(m.call(3, &[1.0]), "null");
}

#[test]
fn error_positions() {
    let mut m = item(
        "a: (t as T) + nope\nb: {\n  let é = '😀'; if (yes) nope\n}\nfunction g(a: int, b: list<int>): int { return nope }\n\
         onC: (a: int): int => a + nope\nd: { x; nope.b }\ne: null.x",
    );
    let positions: Vec<_> = (0..6).map(|i| m.call(i, &[])).map(|e| e.split(' ').nth(1).unwrap().to_owned()).collect();
    assert_eq!(positions, ["1:22", "3:26", "5:48", "6:27", "7:9", "8:4"]);
}

#[test]
fn scripts() {
    let source = ".pragma library\n.import 'b.js' as B\nvar n = x, v = 2\nfunction inc() { n++; return n + v }\nfunction bad() { return nope }\nclass K {}";
    let unit = compile("Test.js", source).unwrap();
    let mut script = load(&unit);
    let set = &script.set;
    script
        .session
        .enter(|ctx| {
            let module = ctx.call_function(set, 0, SCOPE, Val::undefined(), &[]).unwrap();
            for member in &unit.script.as_ref().unwrap().members {
                assert!(!ctx.get(module, member).unwrap().is_undefined(), "{member}");
            }
            let inc = ctx.get(module, "inc").unwrap();
            assert_eq!(ctx.call(inc, Val::undefined(), &[]).unwrap().as_f64(), Some(4.0));
            ctx.set(module, "n", Val::num(10.0)).unwrap();
            assert_eq!(ctx.call(inc, Val::undefined(), &[]).unwrap().as_f64(), Some(13.0));
            assert_eq!(ctx.get(module, "n").unwrap().as_f64(), Some(11.0));
            let bad = ctx.get(module, "bad").unwrap();
            let error = ctx.call(bad, Val::undefined(), &[]).unwrap_err();
            let info = ctx.error_info(error);
            assert_eq!((info.line, info.column, &*info.file), (5, 25, "Test.js"));
        })
        .unwrap();
}

#[test]
fn empty() {
    for source in ["Item {}", "Item { a: 1 }"] {
        load(&compile("Test.qml", source).unwrap());
    }
    load(&compile("Test.js", "").unwrap());
}
