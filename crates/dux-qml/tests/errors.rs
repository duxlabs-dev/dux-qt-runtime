//! Errors: where, which, and that one doesn't hide the next. Messages without a comment are Qt's.

use dux_qml::compile;

fn errors(url: &str, source: &str) -> Vec<String> {
    match compile(url, source) {
        Ok(_) => Vec::new(),
        Err(errors) => errors.iter().map(|e| format!("{}:{} {}", e.pos.line, e.pos.column, e.message)).collect(),
    }
}

fn check(cases: &[(&str, &[&str])]) {
    for (source, expected) in cases {
        assert_eq!(errors("T.qml", source), *expected, "{source}");
    }
}

#[test]
fn declarations() {
    check(&[
        ("Item { property int A }", &["1:21 Property names cannot begin with an upper case letter"]),
        ("Item { property int a; property int a }", &["1:37 Duplicate property name"]),
        ("Item { property int parseInt }", &["1:21 Illegal property name"]),
        ("Item { default property int a; default property int b }", &["1:32 Duplicate default property"]),
        ("Item { readonly readonly property int a: 1 }", &["1:17 Duplicated 'readonly' attribute is not allowed."]),
        ("Item { readonly property int a }", &["1:8 Read-only properties require an initializer."]),
        ("Item { property alias a }", &["1:8 No property alias location"]),
        ("Item { property alias a: 5 }", &["1:26 Invalid alias location"]),
        ("Item { signal A }", &["1:15 Signal names cannot begin with an upper case letter"]),
        ("Item { signal a; signal a }", &["1:25 Duplicate signal name"]),
        ("Item { signal a(int) }", &["1:20 Expected token `identifier'"]),
        ("Item { function A() {} }", &["1:17 Method names cannot begin with an upper case letter"]),
        ("Item { function a() {} function a() {} }", &["1:33 Duplicate method name"]),
        ("Item { function n() {} function n() {} }", &["1:33 Duplicate method name"]),
        ("Item { enum e { A } }", &["1:8 Scoped enum names must begin with an upper case letter"]),
        ("Item { enum E { a } }", &["1:17 Enum names must begin with an upper case letter"]),
        ("Item { enum E { A = 1.5 } }", &["1:21 Enum value must be an integer"]),
        ("Item { enum E { A = 4294967296 } }", &["1:21 Enum value out of range"]),
        ("Item { enum E { A, } property int a }", &["1:20 Expected token `identifier'"]),
        ("Item { property var default }", &["1:21 ECMAScript keyword \"default\" cannot be used as a QML identifier."]),
    ]);
}

#[test]
fn bindings() {
    check(&[
        ("Item { a: 1; a: 2 }", &["1:14 Property value set multiple times"]),
        ("Item { property int a: 1; a: 2 }", &["1:27 Property value set multiple times"]),
        ("Item { f.a: 1; f { a: 2 } }", &["1:16 Property value set multiple times"]),
        ("Item { a: 1; Behavior on a {} }", &[]),
        ("Item { id: A }", &["1:12 IDs cannot start with an uppercase letter"]),
        ("Item { id: a.b }", &["1:12 IDs must contain only letters, numbers, and underscores"]),
        ("Item { id: 5 }", &["1:12 IDs must start with a letter or underscore"]),
        ("Item { id: parseInt }", &["1:12 ID illegally masks global JavaScript property"]),
        ("Item { id: a; id: b }", &["1:15 Property value set multiple times"]),
        ("Item { a b }", &["1:10 Expected token `:'"]),
        ("Item { a: 1 b: 2 }", &["1:13 Expected token `;'"]),
        ("Item { a: [B { }] c: 2 }", &[]),
        ("Item { property list<B> a: [B { }] c: 2 }", &["1:36 Expected token `;'"]),
        ("Item { a: }", &["1:11 Unexpected token `}'"]),
        ("Item { a: (1 }", &["1:14 Expected token `)'"]),
        ("Item { a: { b; ] } }", &["1:16 Expected token `}'"]),
    ]);
}

#[test]
fn components() {
    check(&[
        ("Component {}", &["1:1 Cannot create empty component specification"]),
        ("Component { A {} B {} }", &["1:1 Invalid component body specification"]),
        ("Component { a: 5; A {} }", &["1:13 Component elements may not contain properties other than id"]),
        ("Component { property int a; A {} }", &["1:1 Component objects cannot declare new properties."]),
        ("Item { component A: B {} component A: B {} }", &["1:26 Inline component names must be unique per file"]),
        ("Item { component A: B { component C: D {} } }", &["1:25 Nested inline components are not supported"]),
    ]);
}

#[test]
fn documents() {
    check(&[
        ("", &["1:1 Unexpected end of file"]),
        ("item {}", &["1:1 Expected type name"]),
        ("Item {} Item {}", &["1:9 Syntax error"]),
        ("Item {}\n}", &["2:1 Unexpected token `}'"]),
        ("Item { A {", &["1:11 Expected token `}'"]),
        ("pragma Foo\nItem {}", &["1:8 Unknown pragma 'Foo'"]),
        ("import A import B\nItem {}", &["1:10 Expected token `;'"]),
        ("import A as b\nItem {}", &["1:13 Invalid import qualifier 'b': must start with an uppercase letter"]),
        ("import 'a.js'\nItem {}", &["1:8 Script import requires a qualifier"]),
        ("import 'a.js' as A; import 'b.js' as A\nItem {}", &["1:38 Script import qualifiers must be unique."]),
        ("import A 2.x\nItem {}", &["1:10 Expected token `version number'"]),
        ("Item { /* }", &["1:8 Unclosed comment at end of file", "1:12 Expected token `}'"]),
    ]);
}

#[test]
fn several() {
    let source = "import QtQuick\nItem {\n  a: 1 +\n  }\n  property int B: 1\n";
    assert_eq!(errors("T.qml", source).len(), 2);
    let source = "Item {\n  a: * 2\n  b: { let c; let c }\n  C { d: (1]\n    e: 1 2\n    f: 1 }\n  g h\n  i: {\n    x y\n  }\n}\n";
    let lines: Vec<_> = errors("T.qml", source).iter().map(|e| e.split(':').next().unwrap().to_owned()).collect();
    // An open bracket takes the rest of its object with it.
    assert_eq!(lines, ["2", "3", "4", "7", "9"]);
}

#[test]
fn in_scripts() {
    check(&[
        ("Item { a: { b c } }", &["1:15 Expected token `;'"]),
        ("Item {\n  é: { '😀'; if } }", &["2:17 Expected token `('"]),
        ("Item { a: b as string }", &["1:16 Syntax error"]),
        ("Item { function f(a?: int) {} }", &["1:20 Expected token `,'"]),
        ("Item { a: { interface A {} } }", &["1:23 Expected token `;'"]),
        ("Item { a: b! }", &["1:12 Expected token `;'"]),
    ]);
    assert_eq!(errors("a.js", "var a\n  b c")[0], "2:5 Expected token `;'");
    assert_eq!(errors("a.js", ".import 'b.js'\n")[0], "1:1 Script import requires a qualifier");
    assert_eq!(errors("a.js", ".foo\n")[0], "1:1 Syntax error");
    assert!(!errors("a.js", "function f(a: int) {}").is_empty());
}

#[test]
fn deep_nesting() {
    const DEEP: usize = if cfg!(miri) { 1_100 } else { 100_000 };
    let deep = |open: &str, close: &str, n: usize| format!("Item {{ a: {}1{} }}", open.repeat(n), close.repeat(n));
    assert!(!errors("T.qml", &deep("(", ")", DEEP)).is_empty());
    assert!(!errors("T.qml", &deep("if (1) ", "", DEEP)).is_empty());
    assert!(!errors("T.qml", &"A {".repeat(DEEP)).is_empty());
    let templates = errors("T.qml", &deep("`${", "}`", DEEP));
    assert_eq!(templates, ["1:311 Maximum statement or expression depth exceeded"]);
    assert_eq!(errors("T.qml", &deep("\u{1}", "", DEEP))[0], "1:11 Illegal character");
    assert_eq!(errors("T.qml", &deep("😀 ", "", DEEP))[0], "1:11 Illegal character");
    assert!(errors("T.qml", &deep("`${", "}`", 50)).is_empty());
    assert!(errors("T.qml", &deep("(", ")", 50)).is_empty());
}

/// Whatever is in a file, compiling it ends without a panic.
#[test]
fn damaged_documents() {
    const SOURCE: &str = "//@ pragma X\npragma Singleton\nimport QtQuick 2.1 as Q\nimport 'a.js' as A\n@B { c: 1 }\nItem {\n  \
        id: root; property list<Item> l: [Item { id: q }, Q.Item {}]\n  default required property var x\n  \
        width: parent?.w.x ?? (root.h as Foo) / 2\n  t: `a${ {b: \"}\"}.b }é`; r: /[/]x\\//g\n  \
        Behavior on x { NumberAnimation { duration: -3 } }\n  onClicked: (m) => { root.l = q; f(m) }\n  \
        function f(a: int, {b}, c = 3): list<int> { return f(Math.max(a, t)) }\n  \
        signal s(int a, b: var); enum E { A, B = -2 } component C: Item {}\n  a: if (x) y; else { z }\n}\n";
    assert_eq!(errors("T.qml", SOURCE), [""; 0]);
    let mut state = 1u64;
    let mut random = |n: usize| {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (state >> 33) as usize % n
    };
    let chars: Vec<char> = SOURCE.chars().collect();
    for i in (0..chars.len()).step_by(if cfg!(miri) { 97 } else { 1 }) {
        errors("T.qml", &chars[..i].iter().collect::<String>());
        errors("T.js", &chars[i..].iter().collect::<String>());
    }
    for _ in 0..if cfg!(miri) { 10 } else { 4_000 } {
        let mut damaged = chars.clone();
        for _ in 0..=random(4) {
            let at = random(damaged.len());
            match random(3) {
                0 => drop(damaged.remove(at)),
                1 => damaged[at] = chars[random(chars.len())],
                _ => damaged.insert(at, ['{', '}', '(', '`', '"', '\\', '/', '\n', '\0', '😀'][random(10)]),
            }
        }
        errors("T.qml", &damaged.into_iter().collect::<String>());
    }
}

/// What Qt says of each of these.
#[test]
fn stray_semicolons() {
    let at = |members: &str| {
        let errors = dux_qml::compile("file:///A.qml", &format!("import QtQuick\nItem {{\n{members}\n}}"));
        errors.err().map(|all| all.iter().map(|e| (e.pos.line, e.pos.column)).collect::<Vec<_>>())
    };
    for good in [
        "property int a: 5;;",
        "property int q: {5};",
        "property Item q: Item {};",
        "property list<Item> q: [Item {}];",
        "property alias b: r.x;;\nid: r",
        "Component.onCompleted: function() {};",
        "Component.onCompleted: () => {};",
        "Component.onCompleted: if (x) y = 1; else y = 2;",
        "id: r\n;height: 1",
        "signal x();",
        "Component.onCompleted: ; property int b: 2",
        "property var c: ;",
        "width: ;",
        "Component.onCompleted: if (x) ; else ;",
    ] {
        assert_eq!(at(good), None, "{good}");
    }
    for (bad, column) in [
        ("height: 3;;", 11),
        ("property int a;;", 16),
        ("signal x;;", 10),
        ("component C: Item {};", 21),
        ("Item {};", 8),
        ("property int q: {5};;", 21),
        ("data: [Item {}];", 16),
        ("font { };", 9),
        ("function f() {};", 16),
        ("Component.onCompleted: { };", 27),
        ("Component.onCompleted: ;;", 25),
        ("Component.onCompleted: if (x) y = 1; else ;;", 44),
        ("Component.onCompleted: while (false);", 24),
        ("Component.onCompleted: if (x) { y = 1 };", 40),
        ("Component.onCompleted: try { } catch (e) { };", 45),
    ] {
        assert_eq!(at(bad), Some(vec![(3, column)]), "{bad}");
    }
}
