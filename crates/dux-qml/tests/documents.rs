//! What documents compile to.

use dux_qml::Diagnostic;
use dux_qml::unit::*;

fn compile(url: &str, source: &str) -> Result<Tree, Vec<Diagnostic>> {
    dux_qml::compile(url, source).map(|unit| unit.tree().expect("a unit can be read"))
}

fn unit(source: &str) -> Tree {
    compile("dir/Test.qml", source).unwrap_or_else(|e| panic!("{source}\n{e:#?}"))
}

/// The unit of `Item { ... }`.
fn item(members: &str) -> Tree {
    unit(&format!("Item {{ {members}\n}}"))
}

fn value(members: &str) -> Bound {
    item(members).objects[0].bindings[0].value.clone()
}

fn free(f: &Function) -> Vec<String> {
    f.free.iter().map(|f| format!("{}{}", f.name, if f.written { "=" } else { "" })).collect()
}

/// The free names of the only function.
fn names(members: &str) -> Vec<String> {
    let unit = item(members);
    assert_eq!(unit.functions.len(), 1, "{members}");
    free(&unit.functions[0])
}

fn ty(name: &str) -> TypeName {
    match name.rsplit_once('.') {
        Some((q, n)) => TypeName { qualifier: Some(q.into()), name: n.into() },
        None => TypeName { qualifier: None, name: name.into() },
    }
}

#[test]
fn header() {
    let unit = unit(
        "//@ pragma Env A=b c\n// text\n//@ pragma UseQApplication \npragma Singleton\n\
         pragma ComponentBehavior: Bound; pragma ValueTypeBehavior: Copy, Addressable\n\
         import QtQuick\nimport QtQuick.Controls 2.15 as QQC; import Foo 3\nimport \"../Widgets\"\n\
         import 'util.js' as Util\n//@ pragma Late\nItem {}",
    );
    assert!(unit.singleton);
    assert_eq!(unit.pragmas[0], ("ComponentBehavior".into(), vec!["Bound".into()]));
    assert_eq!(unit.pragmas[1], ("ValueTypeBehavior".into(), vec!["Copy".into(), "Addressable".into()]));
    let imports: Vec<_> = unit.imports.iter().map(|i| (i.kind.clone(), i.version, i.alias.as_deref())).collect();
    assert_eq!(
        imports,
        [
            (ImportKind::Module("QtQuick".into()), None, None),
            (ImportKind::Module("QtQuick.Controls".into()), Some((2, 15)), Some("QQC")),
            (ImportKind::Module("Foo".into()), Some((3, ANY_MINOR)), None),
            (ImportKind::Directory("../Widgets".into()), None, None),
            (ImportKind::Script("util.js".into()), None, Some("Util")),
        ]
    );
    assert_eq!(unit.imports[2].pos, Pos { line: 7, column: 38 });
}

#[test]
fn properties() {
    let unit = item(
        "default property list<QQC.Button> buttons\n required readonly final property int a: 1\n\
         final readonly property var b: 2; property QQC.Button c\n required width; property alias d: x.y.z\n\
         property alias e: x",
    );
    let p = &unit.objects[0].properties;
    let flags = |p: &Property| (p.default, p.required, p.readonly, p.is_final);
    assert_eq!(
        (&*p[0].name, &p[0].ty, flags(&p[0])),
        ("buttons", &PropertyType::List(ty("QQC.Button")), (true, false, false, false))
    );
    assert_eq!((&p[1].ty, flags(&p[1])), (&PropertyType::Named(ty("int")), (false, true, true, true)));
    assert_eq!((&p[2].ty, flags(&p[2])), (&PropertyType::Named(ty("var")), (false, false, true, true)));
    assert_eq!(p[3].ty, PropertyType::Named(ty("QQC.Button")));
    assert_eq!((&*p[4].name, &p[4].ty, flags(&p[4])), ("width", &PropertyType::Inherited, (false, true, false, false)));
    assert_eq!(p[5].alias, Some(vec!["x".into(), "y".into(), "z".into()]));
    assert_eq!((&p[6].ty, p[6].alias.as_ref().map(Vec::len)), (&PropertyType::Alias, Some(1)));
    // An alias has no binding.
    assert_eq!(unit.objects[0].bindings.len(), 2);
}

#[test]
fn contextual_keywords_are_names() {
    let unit = item(
        "property int property: 1; property int signal; signal: 2; property int required; required: 3\n\
         property int component; component: 4; property int on: 5; property int readonly; readonly: 6\n\
         property var list: 7; required property int final; final: 8; property bool async: true; pragma: 9",
    );
    let values: Vec<_> = unit.objects[0].bindings.iter().map(|b| (&*b.name, &b.value)).collect();
    assert_eq!(values.len(), 10);
    assert_eq!(values[1], ("signal", &Bound::Number(2.0)));
    assert_eq!(values[7], ("final", &Bound::Number(8.0)));
}

#[test]
fn signals() {
    let unit = item("signal a; signal b()\nsignal c(int x, list<var> y, var z)\nsignal d(x: int, y: QQC.Button)");
    let s = &unit.objects[0].signals;
    assert!(s[0].params.is_empty() && s[1].params.is_empty());
    let c = [("x".into(), Some(ty("int"))), ("y".into(), Some(ty("list<var>"))), ("z".into(), Some(ty("var")))];
    assert_eq!(s[2].params, c);
    assert_eq!(s[3].params, [("x".into(), Some(ty("int"))), ("y".into(), Some(ty("QQC.Button")))]);
}

#[test]
fn enums() {
    let unit = item("enum E { A, B = 5, C, D = -2, F, G = 0x10, H }");
    let (name, values) = &unit.objects[0].enums[0];
    assert_eq!(&**name, "E");
    let values: Vec<_> = values.iter().map(|(n, v)| (&**n, *v)).collect();
    assert_eq!(values, [("A", 0), ("B", 5), ("C", 6), ("D", -2), ("F", -1), ("G", 16), ("H", 17)]);
}

#[test]
fn methods() {
    let unit = item(
        "function f(a: int, b, c: list<Item>, {d, e}, g = 5, ...h): QQC.Button { return a }\n\
         function* gen() { yield 1 }\nfunction none(): void {} function same() {}",
    );
    let f = &unit.functions[0];
    assert_eq!((&*f.name, f.kind, f.returns.as_deref().cloned()), ("f", FunctionKind::Method, Some(ty("QQC.Button"))));
    let params: Vec<_> = f.params.iter().map(|p| (&*p.name, p.ty.clone())).collect();
    let expected = [
        ("a", Some(ty("int"))),
        ("b", None),
        ("c", Some(TypeName { qualifier: None, name: "list<Item>".into() })),
        ("", None),
        ("g", None),
        ("h", None),
    ];
    assert_eq!(params, expected);
    assert!(f.free.is_empty(), "types are no names: {:?}", f.free);
    assert!(unit.functions[1].is_generator && !f.is_generator);
    assert_eq!(unit.functions[2].returns.as_deref(), Some(&ty("void")));
    assert_eq!(unit.objects[0].methods, [0, 1, 2, 3]);
}

#[test]
fn literals() {
    let cases = [
        ("a: true", Bound::Bool(true)),
        ("a: -5", Bound::Number(-5.0)),
        ("a: +.5", Bound::Number(0.5)),
        ("a: 0xff", Bound::Number(255.0)),
        ("a: 1e3", Bound::Number(1000.0)),
        ("a: 'x\\n\\u0041'", Bound::String("x\nA".into())),
        ("a: `x`", Bound::String("x".into())),
        ("a: null", Bound::Null),
        ("a: undefined", Bound::Undefined),
        ("a: QT_TR_NOOP('x')", Bound::String("x".into())),
    ];
    for (source, expected) in cases {
        assert_eq!(value(source), expected, "{source}");
    }
    for source in ["a: `x${b}`", "a: !5", "a: 5 + 5", "a: -'5'", "a: b", "a: { 5 }", "a: []", "a: 1, 2", "a: (5)"] {
        assert_eq!(value(source), Bound::Script(0), "{source}");
    }
    // For a signal the engine reports it; a property may have such a name.
    assert_eq!(value("onPrimary: '#fff'"), Bound::String("#fff".into()));
}

#[test]
fn translations() {
    let translation = |context: &str, text: &str, comment: &str, plural, id| {
        Bound::Translation(Box::new(Translation {
            context: context.into(),
            text: text.into(),
            comment: comment.into(),
            plural,
            id,
        }))
    };
    assert_eq!(value("a: qsTr('x')"), translation("Test", "x", "", -1, false));
    assert_eq!(value("a: qsTr('x', 'y', 3)"), translation("Test", "x", "y", 3, false));
    assert_eq!(value("a: qsTranslate('c', 'x')"), translation("c", "x", "", -1, false));
    assert_eq!(value("a: qsTrId('i', 2)"), translation("Test", "i", "", 2, true));
    for source in ["a: qsTr('x', 5)", "a: qsTr('x' + 'y')", "a: qsTr('%1').arg(5)", "a: qsTr('x', '', n)"] {
        assert_eq!(value(source), Bound::Script(0), "{source}");
    }
    let with_pragma = unit("pragma Translator: 'Other'\nItem { a: qsTr('x') }");
    assert_eq!(with_pragma.objects[0].bindings[0].value, translation("Other", "x", "", -1, false));
}

#[test]
fn objects_and_groups() {
    let unit = item(
        "font.bold: true; anchors { left: a; margins: 5 } font { pixelSize: 3 }\nLayout.fillWidth: true\n\
         QQC.ToolTip.text: 'x'\nText {}\nNumberAnimation on x {} Behavior on font.size {}\n\
         states: [State {}, State { id: s },]\nborder: Border { width: 1 }\nComponent.onCompleted: f()",
    );
    let root = &unit.objects[0];
    let names: Vec<_> = root.bindings.iter().map(|b| &*b.name).collect();
    assert_eq!(names, ["font", "anchors", "Layout", "QQC", "", "x", "states", "border", "Component"]);
    let Bound::Group(font) = &root.bindings[0].value else { panic!() };
    let names: Vec<_> = font.iter().map(|b| &*b.name).collect();
    assert_eq!(names, ["bold", "pixelSize", "size"], "one group, however often it is written");
    assert!(matches!(font[2].value, Bound::On(_)));
    let Bound::Group(qqc) = &root.bindings[3].value else { panic!() };
    assert!(matches!(&qqc[0].value, Bound::Group(tip) if tip[0].value == Bound::String("x".into())));
    assert!(matches!(&root.bindings[6].value, Bound::List(l) if l.len() == 2));
    let Bound::Group(component) = &root.bindings[8].value else { panic!() };
    assert!(matches!(component[0].value, Bound::Handler(_)));
    assert_eq!(unit.objects.len(), 7);
}

#[test]
fn descendants_follow_their_object() {
    let unit = item("A { B { C {} } D {} } component X: Y { Z {} } E { p: F {} }");
    let shape: Vec<_> = unit.objects.iter().map(|o| (&*o.ty.name, o.end)).collect();
    let expected = [("Item", 9), ("A", 5), ("B", 4), ("C", 4), ("D", 5), ("Y", 7), ("Z", 7), ("E", 9), ("F", 9)];
    assert_eq!(shape, expected);
}

#[test]
fn components() {
    let unit = item(
        "id: root\ncomponent Foo: Rectangle { id: foo; a: foo + root }\n\
         delegate: Component { id: c; Text { id: t; a: t + root + c } }\na: t",
    );
    let c = &unit.components;
    assert_eq!(c.len(), 3);
    let ids = |c: &Component| c.ids.iter().map(|(n, o)| (n.to_string(), *o)).collect::<Vec<_>>();
    assert_eq!((c[0].root, c[0].outer, ids(&c[0])), (0, None, vec![("root".into(), 0), ("c".into(), 2)]));
    assert_eq!(
        (c[1].name.as_deref(), c[1].root, c[1].outer, ids(&c[1])),
        (Some("Foo"), 1, None, vec![("foo".into(), 1)])
    );
    assert_eq!((c[2].name.as_deref(), c[2].root, c[2].outer, ids(&c[2])), (None, 3, Some(0), vec![("t".into(), 3)]));
    let found: Vec<Vec<_>> = unit.functions.iter().map(|f| f.free.iter().map(|f| f.id).collect()).collect();
    // An inline component doesn't see the ids around it, a `Component` does.
    assert_eq!(found[0], [Some((1, 0)), None]);
    assert_eq!(found[1], [Some((2, 0)), Some((0, 0)), Some((0, 1))]);
    assert_eq!(found[2], [None]);
}

#[test]
fn ids_the_engine_must_decide() {
    // If the delegate is a component, `x` is the root's. If not, it's the delegate's.
    let unit = item("id: x\ndelegate: A { b: B { id: x } c: x }\nd: x");
    assert_eq!(unit.components[0].ids.len(), 2);
    assert_eq!(unit.functions[0].free[0].id, None, "in the delegate");
    assert_eq!(unit.functions[1].free[0].id, Some((0, 0)), "in the root");
    // The nearest one above is sure.
    let unit = item("id: x\nA { id: x; c: x }");
    assert_eq!(unit.functions[0].free[0].id, Some((0, 1)));
}

#[test]
fn handlers() {
    let unit = item(
        "onA: mouse.accepted = true\nonB: (x, [y]) => { z = x + y }\nonC: function (m) { return arguments }\n\
         onD: { f(arguments[0]) }\nonE: (function (m) {})\nonFoo_: if (a) b(); else c()\non_X: a\non1: a\nonce: a",
    );
    let f = &unit.functions;
    use FunctionKind::*;
    let kinds: Vec<_> = f.iter().map(|f| f.kind).collect();
    assert_eq!(
        kinds,
        [Handler, HandlerFunction, HandlerFunction, Handler, Handler, Handler, Handler, Binding, Binding]
    );
    assert_eq!(free(&f[0]), ["mouse"]);
    assert_eq!((free(&f[1]), f[1].params.len()), (vec!["z=".into()], 2));
    assert_eq!(&*f[2].params[0].name, "m");
    assert!(f[3].uses_arguments && !f[1].uses_arguments);
    assert_eq!(free(&f[3]), ["f"]);
    assert!(f[0].native.is_some());
    assert!(f[1..5].iter().all(|f| f.native.is_none()));
    assert!(f[5..7].iter().all(|f| f.native.is_some()));
}

#[test]
fn free_names() {
    let cases: &[(&str, &[&str])] = &[
        ("a: b.c + d", &["b", "d"]),
        ("a: b[c].d(e)", &["b", "c", "e"]),
        ("a: Math.max(b, undefined)", &["Math", "b", "undefined"]),
        ("a: ({ b, c: d, [e]: 1, f() { return g } })", &["b", "d", "e", "g"]),
        ("a: { b = 1; c++; d += e; f.g = 1; delete h.i }", &["b=", "c=", "d=", "e", "f", "h"]),
        ("a: { [b, c.d] = e; ({ f, g: h = i, ...j } = k) }", &["b=", "c", "e", "f=", "h=", "i", "j=", "k"]),
        ("a: { for (b of c) d(); for (const e in f) e() }", &["b=", "c", "d", "f"]),
        ("a: { const { b, c: [d], ...e } = f; return b + c + d + e }", &["f", "c"]),
        ("a: { if (x) { var b = 1; let c = 2 } return b + c }", &["x", "c"]),
        ("a: { return b; function b() { return c } }", &["c"]),
        ("a: b.map(c => c + d).filter(function f(e) { return f || e || arguments })", &["b", "d"]),
        ("a: { try { b() } catch (e) { e() } return e }", &["b", "e"]),
        ("a: { class A extends B { c = d; e() { return A } } return new A }", &["B", "d"]),
        ("a: `${b}${`${c}`}`", &["b", "c"]),
        ("a: { b: for (;;) break b }", &[]),
        ("a: typeof b", &["b"]),
        ("a: b as QQC.C", &["$as", "b", "QQC"]),
        ("function f(b = c, { d = e }) { return f(b, d) }", &["c", "e", "f"]),
        ("function f(f) { return f }", &[]),
        ("function f() { f = 1 }", &["f="]),
        ("function f(a: B, c: int): D { let g = (x: E) => x; return (a as F)?.g }", &["$as", "F"]),
    ];
    for (source, expected) in cases {
        let mut found = names(source);
        let mut expected: Vec<_> = expected.iter().map(|s| s.to_string()).collect();
        found.sort();
        expected.sort();
        assert_eq!(found, expected, "{source}");
    }
}

#[test]
fn slots_are_numbered_through() {
    let unit = item("a: b + c; d: 5; e: f; g: h + i + j");
    let first: Vec<_> = (0..=3).map(|f| unit.first_slot(f)).collect();
    assert_eq!(first, [0, 2, 3, 6]);
}

#[test]
fn scripts_end_where_javascript_says() {
    let count = |members: &str| item(members).objects[0].bindings.len();
    // One binding: the next line goes on.
    for source in [
        "a: b\n+ c",
        "a: b\n- c",
        "a: b\n(c)",
        "a: b\n[c]",
        "a: b\n.c",
        "a: b\n?.c",
        "a: b\n? c\n: d",
        "a: b\n/c/ d",
        "a: b\n`c`",
        "a: b\nin c",
        "a: b\ninstanceof c",
        "a: b +\nc",
        "a: b,\nc",
        "a: b =\nc",
        "a: !\nb",
        "a: new\nB",
        "a: b /* \n */ + c",
        "a: b // x\n + c",
        "a: b && c\n|| d\n&& e",
        "a: typeof\nb",
        "a: if (b)\nc\nelse\nd",
        "a: if (b) { }\nelse if (c) d; else { e }",
        "a: try { b() }\ncatch (e) { }\nfinally { }",
        "a: switch (b) { case 1: c; default: d }",
        "a: b ? {\n} : [\n]",
    ] {
        assert_eq!(count(source), 1, "{source}");
    }
    // Two: it doesn't.
    for source in [
        "a: b\nc: d",
        "a: b++\nc: d",
        "a: b;c: d",
        "a: (b)\nc: d",
        "a: [b]\nc: d",
        "a: 'b'\nc: d",
        "a: /[/}]b/g\nc: d",
        "a: b / c / d\ne: f",
        "a: (b) / 2\nc: d /2",
        "a: `${`}`}`\nc: d",
        "a: () => {} c: d",
        "a: function () {} c: d",
        "a: { return 1 } c: d",
        "a: { 'x': 1 } c: d",
        "a: if (b) { } c: d",
        "a: if (b) c; d: e",
        "a: [A {}]\nc: d",
        "a: A {} c: d",
        "a: b ? c : d\ne: f",
        "a: b => c\nd: e",
        "a: { if (x) /}/.test(y) }\nc: d",
        "a: { x = {} / 2 }\nc: d",
        "a: x /* } */\nc: d",
        "a: b.if\nc: d",
        "a: b.class / 2\nc: d / 2",
        "a: ({}) / 2\nc: d",
        "a: function () { return /}/ }\nc: d",
        "a: async function () {}\nc: d",
    ] {
        assert_eq!(count(source), 2, "{source}");
    }
}

#[test]
fn objects_in_braces() {
    // Qt's grammar: an object if a string or number is the first key, a block with a label otherwise.
    let object = item("a: { 'b': 1, c: 2 }").functions[0].native.take().unwrap();
    assert_eq!(object.ops, [Op::Number(1.), Op::Number(2.), Op::Object(0, 2), Op::Return]);
    assert_eq!(object.names.iter().map(|s| &**s).collect::<Vec<_>>(), ["b", "c"]);
    assert_eq!(names("a: { b: c }"), ["c"]);
    assert!(compile("T.qml", "Item { a: { b: 1, c: 2 } }").is_err());
    assert!(free(&item("a: {}").functions[0]).is_empty());
}

#[test]
fn strings_over_several_lines() {
    assert_eq!(item("a: 'b\nc'; d: 'e\r\nf' + g\nh: i").functions[1].pos, Pos { line: 4, column: 4 });
    let unit = item("a: 'b\nc'; d: x\ne: f");
    assert_eq!(unit.objects[0].bindings[0].value, Bound::String("b\nc".into()));
    assert_eq!(unit.functions[0].pos, Pos { line: 2, column: 8 });
    assert_eq!(unit.functions[1].pos, Pos { line: 3, column: 4 });
}

#[test]
fn positions() {
    let unit = unit("Item {\r\n  é: '😀' + b\r\n  c: \"é\"; d: e\r\n\tText { onF: g }\r\n}");
    let at = |line, column| Pos { line, column };
    let f: Vec<_> = unit.functions.iter().map(|f| f.pos).collect();
    assert_eq!(f, [at(2, 6), at(3, 14), at(4, 14)]);
    assert_eq!(unit.objects[1].pos, at(4, 2));
    assert_eq!(unit.objects[0].bindings[2].pos, at(3, 11));
}

#[test]
fn annotations_and_byte_order_mark() {
    let unit = unit("\u{feff}@Deprecated { reason: 'x' }\nItem { @A.B {} @C { d: 5 } property int a: 1 }");
    assert_eq!((unit.objects.len(), unit.objects[0].properties.len()), (1, 1));
}

#[test]
fn native_programs() {
    use Op::*;
    let native = |members: &str| item(members).functions[0].native.clone();
    let ops = |members: &str| native(members).unwrap_or_else(|| panic!("{members}")).ops.clone();
    assert_eq!(ops("a: [b]"), [Load(0), Array(1), Return]);
    assert_eq!(ops("a: ({})"), [Object(0, 0), Return]);
    assert_eq!(ops("a: b.c"), [Load(0), Get(0), Return]);
    assert_eq!(ops("a: b?.c.d"), [Load(0), GetOptional(0, 3), Get(1), Return]);
    assert_eq!(ops("a: (b?.c).d"), [Load(0), GetOptional(0, 2), Get(1), Return]);
    assert_eq!(ops("a: b ? 1 : 'c'"), [Load(0), JumpIfFalse(4), Number(1.0), Jump(5), String(0), Return]);
    assert_eq!(ops("a: b as C"), [Load(1), Load(2), As, Return]);
    for source in ["a: { if (b) return 1 }", "a: { if (b) 1; ; }"] {
        assert_eq!(ops(source), [Load(0), JumpIfFalse(4), Number(1.0), Return, Undefined, Return], "{source}");
    }
    assert_eq!(ops("a: { { b; } }"), [Load(0), Return]);
    assert_eq!(ops("a: Math.PI * b"), [Number(std::f64::consts::PI), Load(1), Mul, Return]);
    assert_eq!(ops("a: b = 1"), [Number(1.), SetFree(0), Return]);
    assert_eq!(ops("a: b.c = 1"), [Load(0), Number(1.), Set(0), Return]);
    assert_eq!(ops("a: b()"), [CallFree(0, 0), Return]);
    assert_eq!(ops("a: b.c(1)"), [Load(0), Number(1.0), Call(0, 1), Return]);
    assert_eq!(ops("a: b?.c(1)"), [Load(0), SkipNullish(4), Number(1.0), Call(0, 1), Return]);
    assert_eq!(ops("a: b[0] | 0"), [Load(0), Number(0.0), Index, Number(0.0), Bit(BitFn::Or), Return]);
    assert_eq!(ops("a: { const c = b; return c }"), [Load(0), Local(0), Return]);
    assert_eq!(ops("a: -5 * 2 + 'px'"), [String(0), Return]);
    for source in [
        "a: Qt.alpha(b, 0.5).r * 2",
        "a: b ? c() : d.e + 1",
        "a: b() + 1",
        "a: b().c",
        "a: b(c())",
        "a: b(c(), d)",
        "a: { const c = b(); return c.d }",
        "a: [b()]",
        "a: b.c = d()",
        "a: (b = 1) + c",
        "a: { b = 1; return c }",
        "a: b = (c.d = 1)",
        "a: b++",
        "a: typeof b",
        "a: new B",
        "a: /b/",
        "a: Math.foo",
        "a: Math",
        "a: Math.abs()",
        "a: Math.pow(b)",
    ] {
        assert!(native(source).is_some(), "{source}");
    }
    for source in [
        "a: [b, ,]",
        "a: [...b]",
        "a: ({...b})",
        "a: ({get b() { return c }})",
        "a: ({__proto__: b})",
        "a: ({[key]: b})",
        "a: this.b",
        "a: b?.()",
        "a: Math.max(...b)",
        "a: () => b",
        "a: { b; c }",
        "a: eval(b)",
    ] {
        assert_eq!(native(source), None, "{source}");
    }
    // Only the runs that get there are left to the bytecode.
    assert_eq!(ops("a: { if (b) c; let d }"), [Load(0), JumpIfFalse(3), Leave, Undefined, Undefined, Return]);
    let shadowed = unit("import 'm.js' as Math\nItem { a: Math.max(1, b) }");
    assert_eq!(shadowed.functions[0].native, None);
}

#[test]
fn scripts() {
    let source = "// c\n.pragma library\n.import \"other.js\" as Other\n.import QtQuick 2.0 as Quick\n\
                  var a = 1, { b } = Other.c\nfunction f(x) { a = x; return g() + Qt.d }\nfunction g() {}\nlet h; const i = 1\n\
                  class J {}\nif (a) { var k; let l }\nm = 1\n";
    let unit = compile("dir/util.js", source).unwrap();
    let script = unit.script.as_ref().unwrap();
    assert!(script.library);
    assert_eq!(script.members.iter().map(|m| &**m).collect::<Vec<_>>(), ["a", "b", "f", "g", "h", "i", "J", "k"]);
    assert_eq!(unit.imports.len(), 2);
    assert_eq!(unit.imports[1].kind, ImportKind::Module("QtQuick".into()));
    assert_eq!(unit.functions[0].kind, FunctionKind::Script);
    assert_eq!(free(&unit.functions[0]), ["Other", "Qt", "m=", "$replaced="]);
    // `f` assigns a variable of the file.
    assert_eq!(
        unit.functions[1..].iter().map(|f| (&*f.name, f.kind)).collect::<Vec<_>>(),
        [("g", FunctionKind::Declared)]
    );
    assert!(!compile("a.js", "").unwrap().script.unwrap().library);
}

/// Contexts are per file, not per path.
#[test]
fn context_of_translations() {
    let unit = compile("qrc:/a.b/Some.ui.qml", "Item { a: qsTr('x') }").unwrap();
    assert!(matches!(&unit.objects[0].bindings[0].value, Bound::Translation(t) if &*t.context == "Some.ui"));
}

#[test]
fn arrow_after_line_break() {
    // Qt 6.12.1 accepts the arrow on the line following its parameters.
    let tree = item("property var ops: ({ a: ()\n => 4, b: (x)\r\n=> x + delta })");
    assert_eq!(free(&tree.functions[0]), ["delta"]);
}

#[test]
fn arrow_after_line_break_in_files() {
    compile("a.js", "export var f = (x)\n  => x").unwrap();
    for (url, source) in [("a.js", "var f = (x)\n  => x"), ("a.mjs", "export var f = (x)\n  => x")] {
        compile(url, source).unwrap();
        let errors = compile(url, &format!("{source} )")).unwrap_err();
        assert_eq!((errors[0].pos.line, errors[0].pos.column), (2, 8), "{url}: {errors:?}");
    }
}
