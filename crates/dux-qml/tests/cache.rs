//! The cache on disk: what it gives is what the compiler would, whatever happened to its files.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use dux_qml::cache::{clean, load_dir};
use dux_qml::{compile, load, load_all};

const HOUR: Duration = Duration::from_secs(3600);

/// Something of everything a unit can hold.
const DOCUMENT: &str = r#"//@ pragma Env A=b
pragma Singleton
pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls 2.15 as Controls
import "../Widgets"
import "util.js" as Util
Controls.Button {
    id: root
    enum Kind { A, B = -7, C = 2147483647 }
    property int a: -0
    default property list<Item> items
    readonly property var v: [1, "é😀", null, undefined, true]
    children: [Item { x: 1e300 }, Item {}]
    required property string s
    required width
    property alias text: label.font.bold
    signal done(int code, var other)
    function f(a: int, { b }, ...c): string { return a + b + c + root.x }
    function* g() { yield arguments }
    x: Math.max(y * 2, 0.1) + (Util.z ? 1 : -Infinity)
    y: root?.parent?.first(1, "a") ?? null
    label: qsTr("Hello", "there", 3)
    tip: qsTrId("id")
    font { bold: true; family: a as Text }
    Layout.fillWidth: true
    onClicked: { if (a[0] | 1) done(1, 2); else a = 5 }
    onDone: (code, other) => { switch (code) { case 1: return } }
    NumberAnimation on x { to: 5 }
    Behavior on y {}
    component Inner: Rectangle { id: inner; color: "red" }
    delegate: Component { Text { id: label; text: `${root.a} px` } }
}
"#;

struct Dir(tempfile::TempDir);

impl Dir {
    fn new() -> Dir {
        Dir(tempfile::tempdir().unwrap())
    }
    fn cache(&self) -> PathBuf {
        self.0.path().join("a/cache")
    }
    fn entries(&self) -> Vec<PathBuf> {
        let mut entries: Vec<_> = fs::read_dir(self.cache()).unwrap().map(|e| e.unwrap().path()).collect();
        entries.sort();
        entries
    }
}

fn age(path: &Path, age: Duration) {
    File::options().write(true).open(path).unwrap().set_modified(SystemTime::now() - age).unwrap();
}

fn age_of(path: &Path) -> Duration {
    SystemTime::now().duration_since(fs::metadata(path).unwrap().modified().unwrap()).unwrap_or_default()
}

#[test]
fn gives_what_the_compiler_does() {
    let dir = Dir::new();
    let script = ".pragma library\n.import 'b.js' as B\nvar a = B.c\nfunction f() { return a }";
    for (url, source) in [("a/T.qml", DOCUMENT), ("a/t.js", script), ("a/E.qml", "Item {}"), ("e.js", "")] {
        let expected = compile(url, source).unwrap_or_else(|e| panic!("{e:#?}"));
        let before = if dir.cache().exists() { dir.entries() } else { Vec::new() };
        assert_eq!(*load(url, source, &dir.cache()).unwrap(), expected);
        let entry = dir.entries().into_iter().find(|e| !before.contains(e)).unwrap();
        // Compiling again would write it again.
        age(&entry, HOUR);
        assert_eq!(*load(url, source, &dir.cache()).unwrap(), expected);
        assert!(age_of(&entry) >= HOUR);
    }
    assert_eq!(dir.entries().len(), 4);
}

#[test]
fn an_entry_is_for_one_source_and_url() {
    let dir = Dir::new();
    for (url, source) in [("a.qml", "Item {}"), ("b.qml", "Item {}"), ("a.qml", "AItem {}"), ("a.qmlA", "Item {}")] {
        assert_eq!(*load(url, source, &dir.cache()).unwrap(), compile(url, source).unwrap());
    }
    assert_eq!(dir.entries().len(), 4);
    // An entry under the name of another, as a mistaken copy would leave.
    let entries = dir.entries();
    fs::copy(&entries[0], &entries[1]).unwrap();
    for (url, source) in [("a.qml", "Item {}"), ("b.qml", "Item {}"), ("a.qml", "AItem {}"), ("a.qmlA", "Item {}")] {
        assert_eq!(*load(url, source, &dir.cache()).unwrap(), compile(url, source).unwrap());
    }
}

#[test]
fn damaged_entries_are_written_again() {
    let dir = Dir::new();
    let source = "Item { x: y + 1; text: qsTr('a') }";
    // Not the one from the cache: that is the entry itself, which only this test writes to.
    let expected = compile("a.qml", source).unwrap();
    load("a.qml", source, &dir.cache()).unwrap();
    let entry = &dir.entries()[0];
    let good = fs::read(entry).unwrap();
    let check = |bytes: &[u8]| {
        fs::write(entry, bytes).unwrap();
        assert_eq!(*load("a.qml", source, &dir.cache()).unwrap(), expected);
        assert!(fs::read(entry).unwrap() == good);
    };
    for at in (0..good.len()).step_by(if cfg!(miri) { good.len() / 3 } else { 1 }) {
        let mut bytes = good.clone();
        bytes[at] ^= 1 << (at % 8);
        check(&bytes);
        check(&good[..at]);
    }
    check(&[&good[..], b"x"].concat());
    check(&vec![0; good.len()]);
}

#[test]
fn errors() {
    let dir = Dir::new();
    let errors = load("a.qml", "Item { x: }", &dir.cache()).unwrap_err();
    assert_eq!(errors, compile("a.qml", "Item { x: }").unwrap_err());
    assert!(!dir.cache().exists());

    let paths = [("m.qml", dir.0.path().join("missing.qml")), ("d.qml", dir.0.path().to_owned())];
    let loaded = load_all(&paths, &dir.cache());
    let errors: Vec<_> = loaded.iter().map(|l| l.as_ref().unwrap_err()[0].to_string()).collect();
    let expected = match cfg!(windows) {
        // In the words of the system, which has them in its own language.
        true => ["m.qml", "d.qml"].map(|name| {
            let path = if name == "m.qml" { dir.0.path().join("missing.qml") } else { dir.0.path().to_owned() };
            let error = fs::read(path).unwrap_err().to_string();
            format!("{name}:0:0: {}", error.split(" (os error").next().unwrap())
        }),
        false => ["m.qml:0:0: No such file or directory", "d.qml:0:0: Is a directory"].map(String::from),
    };
    assert_eq!(errors, expected);

    // A cache that can't be written is none.
    fs::write(dir.0.path().join("file"), "").unwrap();
    assert!(load("a.qml", "Item {}", &dir.0.path().join("file")).is_ok());
    assert!(load("a.qml", "Item {}", &dir.0.path().join("file/cache")).is_ok());
}

/// Fewer where each takes seconds.
const FILES: usize = if cfg!(miri) { 10 } else { 100 };

/// Files `00.qml` and up, one in ten of them wrong.
fn sources(dir: &Path) -> Vec<(String, PathBuf)> {
    let source = |i: usize| if i % 10 == 3 { "Item {".into() } else { format!("Item {{ x: a{i} + 1 }}\n") };
    fs::create_dir_all(dir.join("sub/.git")).unwrap();
    fs::write(dir.join("sub/.git/no.qml"), "").unwrap();
    fs::write(dir.join("sub/no.txt"), "").unwrap();
    let files = sources_of(dir);
    files.iter().enumerate().for_each(|(i, (_, path))| fs::write(path, source(i)).unwrap());
    files
}

fn check_all(files: &[(String, PathBuf)], cache: &Path) {
    for ((url, path), loaded) in files.iter().zip(load_all(files, cache)) {
        assert_eq!(loaded.map(|u| (*u).clone()), compile(url, &fs::read_to_string(path).unwrap()));
    }
}

#[test]
fn many_files() {
    let dir = Dir::new();
    let files = sources(dir.0.path());
    check_all(&files, &dir.cache());
    check_all(&files, &dir.cache());
    assert_eq!(dir.entries().len(), FILES / 10 * 9);
    assert!(load_all::<&str, &str>(&[], &dir.cache()).is_empty());

    let extra = dir.0.path().join("z.js");
    fs::write(&extra, b"var a = '\xff'").unwrap();
    let url = |path: &Path| format!("file://{}", path.display());
    let loaded = load_dir(dir.0.path(), url, &dir.0.path().join("other")).unwrap();
    assert_eq!(loaded.iter().filter(|(_, l)| l.is_ok()).count(), FILES / 10 * 9 + 1);
    assert!(loaded.iter().map(|(path, _)| path).eq(files.iter().map(|(_, path)| path).chain([&extra])));
    assert_eq!(loaded[0].1.as_ref().unwrap().head().unwrap().url, url(&loaded[0].0));
}

#[test]
#[cfg_attr(miri, ignore = "starts processes")]
fn processes_share_a_directory() {
    const DIR: &str = "DUX_QML_TEST_DIR";
    if let Some(dir) = std::env::var_os(DIR) {
        let dir = Path::new(&dir);
        let files = sources_of(dir);
        for _ in 0..10 {
            check_all(&files, &dir.join("a/cache"));
        }
        return;
    }
    let dir = Dir::new();
    sources(dir.0.path());
    let child = |_| {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command.args(["--exact", "processes_share_a_directory"]).env(DIR, dir.0.path()).spawn().unwrap()
    };
    let mut children: Vec<_> = (0..4).map(child).collect();
    // Meanwhile entries go and break.
    for round in 0.. {
        let done = children.iter_mut().all(|c| c.try_wait().unwrap().is_some());
        if done {
            break;
        }
        for entry in fs::read_dir(dir.cache()).into_iter().flatten().flatten() {
            if round % 5 == 0 && entry.path().extension().is_some_and(|e| e == "unit") {
                // Others may have mapped the entry, so the broken one takes its place.
                let broken = dir.0.path().join("broken");
                let half = fs::read(entry.path()).map(|b| b[..b.len().min(50)].to_vec());
                let _ = half.and_then(|b| fs::write(&broken, b)).and_then(|()| fs::rename(&broken, entry.path()));
            }
        }
        if round % 5 == 1 {
            let _ = clean(&dir.cache(), 10_000);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(children.iter_mut().all(|c| c.wait().unwrap().success()));
    // Nobody left temporary files.
    assert!(dir.entries().iter().all(|e| e.extension().unwrap() == "unit"));
}

fn sources_of(dir: &Path) -> Vec<(String, PathBuf)> {
    (0..FILES).map(|i| (format!("u{i}.qml"), dir.join("sub").join(format!("{i:02}.qml")))).collect()
}

#[test]
fn the_longest_unused_go_first() {
    let dir = Dir::new();
    let urls: Vec<String> = (10..30).map(|i| format!("{i}.qml")).collect();
    let mut paths = Vec::new();
    for (i, url) in urls.iter().enumerate() {
        load(url, "Item {}", &dir.cache()).unwrap();
        let path = dir.entries().into_iter().find(|p| !paths.contains(p)).unwrap();
        age(&path, HOUR * 24 * (i as u32 + 2));
        paths.push(path);
    }
    let size = fs::metadata(&paths[0]).unwrap().len();
    // Using the oldest makes it the newest.
    load(&urls[19], "Item {}", &dir.cache()).unwrap();
    assert!(age_of(&paths[19]) < HOUR);

    for (name, days) in [("1.unit-tmp", 0), ("2.unit-tmp", 2), ("notes.txt", 99)] {
        fs::write(dir.cache().join(name), "x").unwrap();
        age(&dir.cache().join(name), HOUR * 24 * days);
    }
    clean(&dir.cache(), size * 20).unwrap();
    assert_eq!(dir.entries().len(), 22);
    clean(&dir.cache(), size * 12).unwrap();
    let left: Vec<usize> = (0..20).filter(|&i| paths[i].exists()).collect();
    assert_eq!(left, [0, 1, 2, 3, 4, 5, 6, 7, 19]);
    assert!(dir.cache().join("notes.txt").exists() && dir.cache().join("1.unit-tmp").exists());
    assert!(!dir.cache().join("2.unit-tmp").exists());
}

#[test]
fn programs_share_code_but_resolve_their_own_names() {
    let dir = Dir::new();
    let source = "Item { x: a.b; y: c.b; width: a.c; height: c.b + 1; z: c.b + 2 }";
    for _ in 0..2 {
        let u = load("Points.qml", source, &dir.cache()).unwrap();
        assert_eq!(u.program(0), u.program(1));
        assert_ne!(u.free(u.free_of(0).start), u.free(u.free_of(1).start));
        assert_ne!(u.program(0), u.program(2));
        assert_ne!(u.program(3), u.program(4));
    }
}

fn same_after_scan(url: &str, source: &str) {
    let fresh = compile(url, source);
    let resumed = dux_qml::Scan::new(url, source.to_owned()).load(None);
    match (fresh, resumed) {
        (Ok(a), Ok(b)) => assert!(a.bytes() == b.bytes(), "{url}"),
        (Err(a), Err(b)) => assert_eq!(a, b, "{url}"),
        _ => panic!("different acceptance after scanning {url}"),
    }
}

#[test]
fn resuming_starts_at_the_same_token_and_preserves_diagnostics() {
    for text in [
        DOCUMENT,
        "pragma Translator: \"Special\"\nimport Foo as Math\nItem { text: qsTr(\"Hello\"); width: Math.min(1, 2) }",
        "import QtQuick\r\n// é\r\nRectangle { width: missing + }",
        "import 'data.js'\nInvalid {",
        "Item { property string text: 'a\nb' }",
        "// only comments",
        "",
    ] {
        same_after_scan("file:///view.qml", text);
    }
    same_after_scan("file:///lib.js", ".pragma library\n.import 'inner.js' as I\nfunction f() {return I.f()}");
    for url in ["module.js", "module.mjs"] {
        same_after_scan(url, "import {a} from './a.mjs'; export function b(){return a+1}");
        same_after_scan(url, "export function bad( {");
    }
}

#[test]
#[ignore = "DUX_QML_TREE names a staged tree"]
fn scan_corpus() {
    fn walk(dir: &Path, n: &mut usize) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, n);
            } else if matches!(path.extension().and_then(|s| s.to_str()), Some("qml" | "js" | "mjs")) {
                same_after_scan(path.to_str().unwrap(), &fs::read_to_string(path.as_path()).unwrap());
                *n += 1;
            }
        }
    }
    let mut n = 0;
    walk(Path::new(&std::env::var_os("DUX_QML_TREE").unwrap()), &mut n);
    assert!(n > 0, "no documents in DUX_QML_TREE");
}

#[test]
fn read_binding_operands() {
    use dux_qml::unit::Op;

    let source = "Item { x: Style.spacingM * 2; y: parent.height - height; width: Math.max(root.w, root.h);
        height: Theme.itemHeight; visible: parent.enabled && root.hasContent; state: root.mode === 2 ? 'a' : 'b' }";
    let unit = compile("Bar.qml", source).unwrap();
    let mut names = Vec::new();
    for f in 0..unit.function_count() as u32 {
        let program = unit.ops(f).unwrap();
        let mut buffer = vec![Op::Return; program.len()];
        assert!(program.read(&mut buffer[1..]).is_none());
        for op in program.read(&mut buffer).unwrap() {
            if let Op::Get(i) = op {
                names.push(unit.word(*i).unwrap().text());
            }
        }
    }
    assert_eq!(names, ["spacingM", "height", "w", "h", "itemHeight", "enabled", "hasContent", "mode"]);
}

/// The marks that entries start with.
fn marks(dir: &Dir) -> Vec<Vec<u8>> {
    dir.entries().iter().map(|e| fs::read(e).unwrap()[..8].to_vec()).collect()
}

/// Where the first operation of a program is in an entry.
fn first_operation(entry: &[u8], program: u32) -> usize {
    let word = |at: usize| u32::from_le_bytes(entry[at..at + 4].try_into().unwrap()) as usize;
    let size = |at: usize| word(32 + 4 * at);
    let programs = 32 + 48 + 8 * (size(0) + size(1)) + 12 * (size(2) + size(3) + 1 + size(4));
    32 + 48 + word(programs + program as usize * 8) * 8
}

/// An entry with eight of its bytes replaced and a sum that is right again.
fn patched(good: &[u8], at: usize, value: u64) -> Vec<u8> {
    let mut bytes = good.to_vec();
    bytes[at..at + 8].copy_from_slice(&value.to_le_bytes());
    let sum = xxhash_rust::xxh3::xxh3_64(&bytes[32..]);
    bytes[24..32].copy_from_slice(&sum.to_le_bytes());
    bytes
}

/// Windows replaces none that is in use.
#[cfg(not(windows))]
#[test]
fn entries_are_deflated_once_there_is_time() {
    use dux_qml::cache;
    let dir = Dir::new();
    let long = format!("Item {{\n// {}\nproperty int n: absent.x\n}}", "words ".repeat(200));
    let files = [("a.qml", &long[..]), ("b.qml", DOCUMENT), ("c.qml", "Item { x: 1 }"), ("d.js", "")];
    let load_all = || files.map(|(url, source)| load(url, source, &dir.cache()).unwrap());
    let sizes = || -> Vec<_> { dir.entries().iter().map(|e| fs::metadata(e).unwrap().len()).collect() };
    let first = load_all();
    let pending = dir.entries().into_iter().filter(|p| &fs::read(p).unwrap()[..8] == b"dux-qml+").collect::<Vec<_>>();
    assert_eq!(pending.len(), 2);
    let plain = sizes();
    // A start that ends too early leaves them to the next one.
    assert!(load_all() == first && cache::has_plain(&dir.cache()));

    cache::deflate(&dir.cache());
    assert!(!cache::has_plain(&dir.cache()));
    assert!(marks(&dir).iter().all(|m| m == b"dux-qml4"));
    let deflated = sizes();
    assert!(plain.iter().zip(&deflated).all(|(p, d)| d <= p));
    assert!(plain.iter().sum::<u64>() - deflated.iter().sum::<u64>() > 1000);
    // Those from before stay what they are.
    assert_eq!(*first[0], compile("a.qml", &long).unwrap());
    let second = load_all();
    assert!(!cache::has_plain(&dir.cache()));
    for (unit, (url, source)) in second.iter().zip(files) {
        assert_eq!(**unit, cache::as_deflated(&compile(url, source).unwrap()).unwrap());
    }

    // A damaged one is made anew.
    let entry = &pending[0];
    let mut bytes = fs::read(entry).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    fs::remove_file(entry).unwrap();
    fs::write(entry, bytes).unwrap();
    load_all();
    assert_eq!(marks(&dir).iter().filter(|m| *m == b"dux-qml+").count(), 1);
}

#[test]
fn entries_of_another_format_are_replaced() {
    let dir = Dir::new();
    load("a.qml", DOCUMENT, &dir.cache()).unwrap();
    let entry = &dir.entries()[0];
    let mut bytes = fs::read(entry).unwrap();
    bytes[..8].copy_from_slice(b"dux-qml3");
    fs::remove_file(entry).unwrap();
    fs::write(entry, bytes).unwrap();
    assert_eq!(*load("a.qml", DOCUMENT, &dir.cache()).unwrap(), compile("a.qml", DOCUMENT).unwrap());
    assert_eq!((dir.entries().len(), marks(&dir)), (1, vec![b"dux-qml+".to_vec()]));
}

#[test]
fn invalid_mapped_operations_fail_validation() {
    use dux_qml::unit::Op;

    let dir = Dir::new();
    let source = "Item { function f(x) { return x ? ({field: missing + 0.25}) : 'other' } }";
    let expected = compile("ops.qml", source).unwrap();
    load("ops.qml", source, &dir.cache()).unwrap();
    let entry = &dir.entries()[0];
    let good = fs::read(entry).unwrap();
    let check = |at: usize, value: u64| {
        let unit = dux_qml::unit::Unit::open(std::sync::Arc::new(patched(&good, at, value)), 32);
        assert!(unit.is_none_or(|u| u.check_programs().is_none()));
    };
    let mut checked = [false; 5];
    for function in 0..expected.function_count() as u32 {
        let Some(ops) = expected.ops(function) else { continue };
        let first = first_operation(&good, expected.program(function).unwrap());
        for (index, op) in ops.iter().enumerate() {
            let at = first + index * 8;
            let encoded = u64::from_le_bytes(good[at..at + 8].try_into().unwrap());
            check(at, encoded & !255 | 255);
            checked[0] = true;
            let kind = match op {
                Op::Number(0.25) => 1,
                Op::Load(_) => 2,
                Op::String(_) => 3,
                Op::Object(..) => 4,
                Op::Jump(_) | Op::JumpIfFalse(_) => {
                    check(at, encoded & u64::from(u32::MAX) | (index as u64) << 32);
                    continue;
                }
                _ => continue,
            };
            check(at, encoded | u64::from(u32::MAX) << 32);
            checked[kind] = true;
        }
    }
    assert!(checked.into_iter().all(|tested| tested));
}

#[test]
fn invalid_mapped_control_flow_cannot_be_read() {
    use dux_qml::unit::Op;

    let dir = Dir::new();
    let source = "Item { property int s: 0; function f(x) { return x ? x + 1 : 0 } function g(n) { for (let i = 0; i < n; i++) s += i; return s } }";
    let expected = compile("jumps.qml", source).unwrap();
    load("jumps.qml", source, &dir.cache()).unwrap();
    let entry = &dir.entries()[0];
    let good = fs::read(entry).unwrap();
    let mut checked = [false; 2];
    for function in 0..expected.function_count() as u32 {
        let Some(ops) = expected.ops(function) else { continue };
        let first = first_operation(&good, expected.program(function).unwrap());
        for (index, op) in ops.iter().enumerate() {
            let at = first + index * 8;
            let encoded = u64::from_le_bytes(good[at..at + 8].try_into().unwrap());
            let values = match op {
                Op::Jump(_) | Op::JumpIfFalse(_) => {
                    checked[0] = true;
                    [0, index as u64, ops.len() as u64 + 1].map(|to| encoded & u64::from(u32::MAX) | to << 32)
                }
                Op::Counted(..) => {
                    checked[1] = true;
                    [0, ops.len() as u64 + 1, (1 << 24) - 1].map(|end| encoded & !0xffff_ff00 | end << 8)
                }
                _ => continue,
            };
            for value in values {
                fs::write(entry, patched(&good, at, value)).unwrap();
                let unit = load("jumps.qml", source, &dir.cache()).unwrap();
                assert!(unit.check_programs().is_none());
                assert!(unit.ops(function).unwrap().get(index).is_none());
                assert!(unit.native(function).is_none());
            }
        }
    }
    assert!(checked.into_iter().all(|tested| tested));
}

#[test]
fn short_units_finish_in_one_write() {
    use dux_qml::{Scan, cache};
    let dir = Dir::new();
    load("a.qml", "Item { x: 1 }", &dir.cache()).unwrap();
    cache::store(Scan::new("b.qml", "Item { y: 2 }".into()), &dir.cache());
    let entries = dir.entries();
    assert_eq!(entries.len(), 2);
    assert!(marks(&dir).iter().all(|m| m == b"dux-qml4"));
    load("b.qml", "Item { y: 2 }", &dir.cache()).unwrap();
    assert!(!cache::has_plain(&dir.cache()));
}
