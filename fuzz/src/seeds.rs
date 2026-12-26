//! Writes the corpora of the fuzz targets from the documents, shaders and programs in the repository.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use dux_fuzz::bytecode;
use flate2::read::ZlibDecoder;

fn files(dir: &Path, extensions: &[&str], found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())).flatten() {
        let path = entry.path();
        if path.is_dir() {
            files(&path, extensions, found);
        } else if path.extension().is_some_and(|e| extensions.iter().any(|x| e == *x)) {
            found.push(path);
        }
    }
}

struct Corpus {
    dir: PathBuf,
    count: usize,
}

impl Corpus {
    fn new(fuzz: &Path, target: &str) -> Self {
        let dir = fuzz.join("corpus").join(target);
        fs::create_dir_all(&dir).unwrap();
        Self { dir, count: 0 }
    }

    fn add(&mut self, seed: impl AsRef<[u8]>) {
        fs::write(self.dir.join(format!("seed-{:04}", self.count)), seed).unwrap();
        self.count += 1;
    }
}

/// The programs a Rust test has as string literals, a line each.
fn literals(source: &str) -> impl Iterator<Item = String> {
    source.lines().filter_map(|line| serde_json::from_str(line.trim().trim_end_matches(',')).ok())
}

/// Calls at a position of their own each: nested, recursive, in callbacks, getters, classes, `eval` and after `await`.
const SITES: [&str; 6] = [
    "probe(); probe(); for (let i = 0; i < 3; i++) probe()",
    "function f(n) { probe(); if (n) f(n - 1); probe() } f(20)",
    "[3, 1, 2].map(x => probe()); [2, 1].sort(() => probe()); 'ab'.replace(/a/, () => probe())",
    "const o = { get a() { probe(); return 1 }, toString() { probe(); return '' } }; o.a + `${o}`; JSON.stringify(o)",
    "class A { x = probe(); constructor() { probe() } } class B extends A {} new B(); Reflect.construct(A, [])",
    "async function f() { probe(); await null; probe() } f(); eval('probe()'); (function* () { yield probe() })().next()",
];

fn main() {
    let fuzz = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = fuzz.join("..");
    let mut qml = Corpus::new(fuzz, "qml");
    let mut unit_bytes = Corpus::new(fuzz, "unit_bytes");
    let mut js = Corpus::new(fuzz, "js");
    let mut site = Corpus::new(fuzz, "site");
    let mut qsb = Corpus::new(fuzz, "qsb");
    let mut native = Corpus::new(fuzz, "native");

    let mut documents = Vec::new();
    files(&root.join("tests/conformance"), &["qml", "js"], &mut documents);
    for path in documents {
        let source = fs::read_to_string(&path).unwrap();
        if path.extension().is_some_and(|e| e == "js") {
            js.add(&source);
            site.add(&source);
        }
        qml.add(&source);
        let Ok(unit) = dux_qml::compile(&path.to_string_lossy(), &source) else { continue };
        unit_bytes.add([&[0], unit.bytes()].concat());
        unit_bytes.add([&[1], bytecode::payload(&unit.code())].concat());
    }

    for test in ["hostile.rs", "api.rs", "host.rs", "embed_limits.rs", "engine_caps.rs"] {
        let source = fs::read_to_string(root.join("vendor/psychoscript/tests").join(test)).unwrap();
        literals(&source).for_each(|program| {
            site.add(&program);
            js.add(program);
        });
    }
    for program in SITES {
        site.add(program);
    }

    let mut shaders = Vec::new();
    files(&root.join("crates/dux-qsb/tests/data"), &["qsb", "vert", "frag"], &mut shaders);
    for path in shaders {
        let shader = fs::read(&path).unwrap();
        let vertex = path.to_string_lossy().contains(".vert");
        qsb.add([&[u8::from(vertex)], &shader[..]].concat());
        if path.extension().is_some_and(|e| e == "qsb") {
            let mut payload = vec![2 | u8::from(vertex)];
            ZlibDecoder::new(&shader[4..]).read_to_end(&mut payload).unwrap();
            qsb.add(payload);
        }
    }

    for kind in 0..20u8 {
        native.add((0..64u8).map(|i| kind.wrapping_add(i.wrapping_mul(7))).collect::<Vec<_>>());
    }
}
