//! Read the declarative records in qmltyperegistrar output without running the plugin.
use super::Engine;
use dux_conformance::files::Files;
use dux_engine::{Atom, Member, Type, link::TypeLoc};
use std::{
    collections::{BTreeMap as Map, BTreeSet as Set},
    fs,
    path::Path,
    process::ExitCode,
    rc::Rc,
};

#[derive(Default)]
struct Record<'a> {
    kind: &'a str,
    fields: Map<&'a str, Vec<&'a str>>,
    children: Vec<Record<'a>>,
}
impl<'a> Record<'a> {
    fn field(&self, key: &str) -> &'a str {
        self.list(key).first().copied().unwrap_or_default()
    }
    fn list(&self, key: &str) -> &[&'a str] {
        self.fields.get(key).map(Vec::as_slice).unwrap_or_default()
    }
}
fn tokens(mut s: &str) -> Result<Vec<&str>, String> {
    let mut out = vec![];
    while !s.is_empty() {
        if s.starts_with("//") {
            s = s.split_once('\n').map_or("", |(_, r)| r);
            continue;
        }
        if s.starts_with("/*") {
            s = s.split_once("*/").ok_or("unterminated comment")?.1;
            continue;
        }
        let first = s.chars().next().unwrap();
        if first.is_whitespace() || ",;".contains(first) {
            s = &s[first.len_utf8()..];
            continue;
        }
        if first == '"' || first == '\'' {
            let mut escaped = false;
            let end = s[1..]
                .find(|ch| {
                    let stop = ch == first && !escaped;
                    escaped = ch == '\\' && !escaped;
                    stop
                })
                .ok_or("unterminated string")?
                + 1;
            out.push(&s[1..end]);
            s = &s[end + 1..];
            continue;
        }
        let n = if "{}:[]".contains(first) {
            1
        } else {
            s.find(|c: char| c.is_whitespace() || "{}:[],;".contains(c)).unwrap_or(s.len())
        };
        out.push(&s[..n]);
        s = &s[n..];
    }
    Ok(out)
}
fn parse<'a>(t: &mut &'_ [&'a str], kind: &'a str, depth: usize) -> Result<Record<'a>, String> {
    if depth > 64 {
        return Err("excessive nesting".into());
    }
    let mut r = Record { kind, ..Record::default() };
    loop {
        let key = *t.split_off_first().ok_or("unclosed record")?;
        if key == "}" {
            return Ok(r);
        }
        match t.split_off_first().copied() {
            Some("{") => r.children.push(parse(t, key, depth + 1)?),
            Some(":") => {
                let value = *t.split_off_first().ok_or("missing value")?;
                let v = if value == "[" || value == "{" {
                    let n = t.iter().position(|s| *s == if value == "[" { "]" } else { "}" }).ok_or("unclosed list")?;
                    let mut v = t[..n].to_vec();
                    if value == "{" {
                        v = v.chunks(3).map(|c| c[0]).collect()
                    }
                    *t = &t[n + 1..];
                    v
                } else {
                    vec![value]
                };
                r.fields.insert(key, v);
            }
            _ => return Err(format!("expected field or record after {key}")),
        }
    }
}
fn module(s: &str) -> Result<Record<'_>, String> {
    let t = tokens(s)?;
    let start = t.windows(2).position(|w| w == ["Module", "{"]).ok_or("missing Module")?;
    parse(&mut &t[start + 2..], "Module", 0)
}

type Gaps = Map<String, Set<String>>;
fn compare(t: &Type, owner: &Type, r: &Record<'_>, prefix: &str, out: &mut Gaps) {
    for child in &r.children {
        let name = child.field("name");
        let key = Atom::new(name);
        let found = match child.kind {
            "Property" => t.slot(key).is_some(),
            "Signal" => t.signal_named(name).is_some() || matches!(t.member(key), Some(Member::Changed(_))),
            "Method" | "Slot" => matches!(t.member(key), Some(Member::Method(_))),
            "Enum" => {
                let own = owner.enums.get(&key);
                for v in child.list("values") {
                    if own.is_none_or(|e| e.get(Atom::new(v)).is_none())
                        && !owner.enum_values.contains_key(&Atom::new(v))
                        && !t.enum_values.contains_key(&Atom::new(v))
                    {
                        out.entry(format!("enum {name}")).or_default().insert(v.to_string());
                    }
                }
                continue;
            }
            _ => continue,
        };
        if !found && !name.is_empty() {
            let what = match child.kind {
                "Property" => "properties",
                "Signal" => "signals",
                _ => "methods",
            };
            out.entry(format!("{prefix}{what}")).or_default().insert(name.into());
        }
    }
}
fn resolve(e: &Engine, uri: &str, name: &str) -> Option<Result<Rc<Type>, dux_engine::Error>> {
    // The Qt installation separates builtins.qmltypes from the QtQml plugin.
    let uri = match (uri, name) {
        ("QML", "Qt") => return Some(Ok(e.native_type(&dux_engine::builtin::QT))),
        ("QML", "Easing") => "QtQuick",
        ("QML", _) => "QtQml",
        _ => uri,
    };
    Some(match e.module(uri)?.find(Atom::new(name))? {
        TypeLoc::Class(c) => Ok(e.native_type(c)),
        TypeLoc::Qml(o) => e.qml_type(o),
    })
}
fn report(e: &Engine, path: &Path) -> Result<(), String> {
    if path.is_dir() {
        let q = fs::read_to_string(path.join("qmldir")).map_err(|e| e.to_string())?;
        let mut found = false;
        for file in q.lines().filter_map(|line| line.trim().strip_prefix("typeinfo ")?.split_whitespace().next()) {
            let file = path.join(file);
            if !file.is_file() {
                return Err(format!("missing typeinfo {}", file.display()));
            }
            report(e, &file)?;
            found = true;
        }
        return if found { Ok(()) } else { Err("no typeinfo entry in qmldir".into()) };
    }
    let dir = path.parent().ok_or("expected a file")?;
    let qmldir = fs::read_to_string(dir.join("qmldir")).unwrap_or_default();
    let uri = qmldir.lines().map(str::trim).find_map(|l| l.strip_prefix("module ")).unwrap_or("").trim();
    // Controls ships its default style as a sibling plugin. Its own Module is empty.
    let default = qmldir.lines().find_map(|line| {
        line.strip_prefix("default import ")?.split_whitespace().next()?.strip_prefix(uri)?.strip_prefix('.')
    });
    let style = default.map(|name| dir.join(name.replace('.', "/")));
    let qml = style.as_ref().and_then(|p| fs::read_to_string(p.join("qmldir")).ok()).unwrap_or_default();
    let extra = style.and_then(|p| fs::read_to_string(p.join("plugins.qmltypes")).ok()).unwrap_or_default();
    let source = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let records = module(&source)?;
    let mut components = Map::new();
    let mut exports = Map::new();
    for r in &records.children {
        components.insert(r.field("name"), r);
        for export in r.list("exports") {
            if let Some((module, name)) = export.split_whitespace().next().and_then(|s| s.split_once('/')) {
                exports.insert((module, name), Some(r));
            }
        }
    }
    for line in qmldir.lines().chain(qml.lines()) {
        let fields: Vec<_> = line.split_whitespace().filter(|s| *s != "singleton").collect();
        if let [name, .., file] = fields.as_slice()
            && file.ends_with(".qml")
            && name.starts_with(char::is_uppercase)
        {
            exports.entry((uri, *name)).or_insert(None);
        }
    }
    let plugin = if extra.is_empty() { Record::default() } else { module(&extra)? };
    for r in &plugin.children {
        components.insert(r.field("name"), r);
        for export in r.list("exports") {
            if let Some((_, name)) = export.split_whitespace().next().and_then(|s| s.split_once('/')) {
                exports.entry((uri, name)).or_insert(Some(r));
            }
        }
    }
    let uri = if uri.is_empty() && exports.keys().all(|(m, _)| Some(m) == exports.keys().next().map(|k| &k.0)) {
        exports.keys().next().map_or("", |k| k.0)
    } else {
        uri
    };
    let label = if uri.is_empty() { path.file_name().unwrap_or_default().to_str().unwrap_or("Module") } else { uri };
    println!("## {label}\n");
    if exports.is_empty() {
        let imports = qmldir
            .lines()
            .filter_map(|l| l.trim().strip_prefix("import ")?.split_whitespace().next())
            .collect::<Vec<_>>();
        if imports.is_empty() {
            println!("No explicit exports.\n")
        } else {
            println!("No explicit exports. Re-exports {}.\n", imports.join(", "))
        }

        return Ok(());
    }
    let mut absent = vec![];
    let mut broken = vec![];
    let mut details = vec![];
    for ((m, name), record) in &exports {
        let display = if *m == uri { name.to_string() } else { format!("{m}.{name}") };
        let Some(res) = resolve(e, m, name) else {
            absent.push(display);
            continue;
        };
        let t = match res {
            Ok(t) => t,
            Err(err) => {
                broken.push(format!("{display} ({})", err.message.replace('\n', " ")));
                continue;
            }
        };
        let mut gaps = Gaps::new();
        let mut next = *record;
        let mut visited = Set::new();
        while let Some(r) = next {
            if !visited.insert(r.field("name")) {
                break;
            }
            if r.field("name") != r.field("attachedType") {
                compare(&t, &t, r, "", &mut gaps);
            }
            if let Some(a) = components.get(r.field("attachedType")) {
                if let Some(c) = t.class.chain().find_map(|c| c.attached) {
                    compare(&e.native_type(c), &t, a, "attached ", &mut gaps);
                } else {
                    gaps.entry("attached object".into()).or_default().insert(a.field("name").to_string());
                }
            }
            if let Some(ext) = components.get(r.field("extension")) {
                compare(&t, &t, ext, "", &mut gaps)
            }
            next = components.get(r.field("prototype")).copied().filter(|r| r.list("exports").is_empty());
        }
        if !gaps.is_empty() {
            let fields = gaps
                .into_iter()
                .map(|(kind, set)| format!("{kind} ({})", set.into_iter().collect::<Vec<_>>().join(", ")))
                .collect::<Vec<_>>();
            details.push(format!("- **{display}** — {}", fields.join(" · ")));
        }
    }
    println!(
        "{} exports, {} missing, {} unresolved, {} with member gaps.\n",
        exports.len(),
        absent.len(),
        broken.len(),
        details.len()
    );
    if !absent.is_empty() {
        println!("**Missing types** — {}\n", absent.join(", "))
    }
    if !broken.is_empty() {
        println!("**Registered but unresolved** — {}\n", broken.join(", "))
    }
    if !details.is_empty() {
        println!("{}\n", details.join("\n"))
    }
    Ok(())
}
pub fn run(args: &[String]) -> ExitCode {
    if args.is_empty() {
        eprintln!("usage: dux-conformance --missing <file.qmltypes or module directory> ...");
        return ExitCode::FAILURE;
    }
    let engine = Engine::new(Files(None));
    super::register(&engine);
    dux_shell::register(&engine);
    // Locale is registered when the first script opens the JS session.
    engine.js().with(|_| ());
    let mut code = ExitCode::SUCCESS;
    for path in args {
        if let Err(err) = report(&engine, Path::new(path)) {
            eprintln!("{path}: {err}");
            code = ExitCode::FAILURE
        }
    }
    engine.shut_down();
    code
}

#[test]
fn metadata() {
    let r = module(
        r#"import QtQuick.tooling 1.2
    Module { Component { name: "Thing"; exports: ["Sample/Thing 1.0", "Sample/Thing 2.0"]
        Enum {name: "Mode"; values: ["One", "Two"]} Method {name: "f"; Parameter {name: "p"}}
    } }"#,
    )
    .unwrap();
    assert_eq!(r.children[0].list("exports").len(), 2);
    assert_eq!(r.children[0].children[0].list("values"), ["One", "Two"]);
    assert!(module("Module { Component {").is_err());
}

#[test]
fn members_and_attached_enums() {
    let engine = Engine::new(Files(None));
    dux_quick::register(&engine);
    dux_controls::register(&engine);
    let owner = resolve(&engine, "QtQuick.Controls.Material", "Material").unwrap().unwrap();
    let attached = engine.native_type(owner.class.chain().find_map(|c| c.attached).unwrap());
    let meta = module(
        r#"Module{ Component{
        Property{name:"theme"} Property{name:"absent"}
        Signal{name:"themeChanged"} Signal{name:"unknown"}
        Method{name:"notHere"}
        Enum{name:"Theme" ; values:{"Light":0,"Dark":1,"Another":2}}
    }}"#,
    )
    .unwrap();
    let mut gaps = Gaps::new();
    compare(&attached, &owner, &meta.children[0], "attached ", &mut gaps);
    for (kind, name) in [
        ("attached properties", "absent"),
        ("attached signals", "unknown"),
        ("attached methods", "notHere"),
        ("enum Theme", "Another"),
    ] {
        assert_eq!(gaps[kind], Set::from([name.to_string()]));
    }
    engine.shut_down();
}
