//! Run in release mode. Pass a directory to save the same inputs for a Qt run.
//! For document loading run the runtime's ignored calendar_load test.
#[path = "../../dux-engine/tests/common/input.rs"]
mod input;

use dux_engine::{Atom, Engine, Obj};
use dux_qml::unit::Unit;
use input::Input;
use std::{fs, path::Path, sync::Arc, time::Instant};

const URL: &str = "file:///Bench.qml";
fn setup(name: &str, body: &str) -> Engine {
    let text = format!("import QtQuick\n{body}\n");
    if let Some(dir) = std::env::args_os().nth(1) {
        fs::write(Path::new(&dir).join(format!("{name}.qml")), &text).unwrap();
    }
    let mut unit = dux_qml::compile(URL, &text).unwrap().tree().unwrap();
    if matches!(name, "native" | "js") {
        assert_eq!(unit.functions.len(), 1);
        if name == "js" {
            unit.functions[0].native = None;
        }
        assert_eq!(unit.functions[0].native.is_some(), name == "native");
    }
    let e = Engine::new(Input(Arc::new(Unit::from(&unit))));
    dux_quick::register(&e);
    e.on_warning(|e| panic!("{e:?}"));
    e.load(URL).unwrap();
    e
}

fn shutdown(e: Engine) {
    e.shut_down();
    let weak = e.downgrade();
    drop(e);
    assert!(weak.upgrade().is_none(), "engine still retained");
}

fn rss() -> usize {
    fs::read_to_string("/proc/self/status")
        .unwrap_or_default()
        .lines()
        .find_map(|s| s.strip_prefix("VmRSS:")?.split_whitespace().next()?.parse::<usize>().ok())
        .unwrap_or(0)
        * 1024
}

fn create(name: &str, body: &str, n: usize) {
    let e = setup(name, body);
    e.create(URL).unwrap().destroy();
    let before = rss();
    let start = Instant::now();
    let objects: Vec<_> = (0..n).map(|_| e.create(URL).unwrap()).collect();
    let elapsed = start.elapsed();
    println!("{name} {n}: {elapsed:?}");
    if name == "item" && before != 0 {
        println!("{} RSS bytes per Item", rss().saturating_sub(before) / n);
    }
    for o in objects {
        o.destroy();
    }
    shutdown(e);
}

fn update(name: &str, expr: &str, n: usize, rounds: usize) {
    let props: String = (0..n).map(|i| format!("property int p{i}: {expr}\n")).collect();
    let e = setup(name, &format!("QtObject {{ property int input: 0\n{props}}}"));
    let o = e.create(URL).unwrap();
    let slot = o.ty().slot(Atom::new("input")).unwrap();
    let start = Instant::now();
    for i in 1..=rounds {
        o.set(slot, i as f64);
    }
    println!("{name} {rounds} x {n}: {:?}", start.elapsed());
    for i in 0..n {
        assert_eq!(o.get_named(&format!("p{i}")).unwrap().number(), (rounds + 1) as f64);
    }
    o.destroy();
    drop(o);
    shutdown(e);
}

fn tree(o: &Obj, all: &mut Vec<dux_engine::object::WeakObj>) {
    all.push(o.downgrade());
    for child in o.owned_children() {
        tree(&child, all);
    }
}

fn main() {
    create("item", "Item {}", 20000);
    create(
        "small",
        "QtObject { property int v: 1
 property int a: v+1
 property int b: v+2
 property int c: v+3
 property int d: v+4
 property int f: v+5 }",
        10000,
    );
    let delegate = format!(
        "Item {{ id: row; property int v: 1; width: v+2; height: v+3
 {} }}",
        "Item { width: row.width+1; height: row.height+1; onWidthChanged: { if (width < 0) visible = false } }\n"
            .repeat(29)
    );
    create("delegate", &delegate, 1000);
    update("fanout", "input+1", 1000, 1000);
    update("native", "input+1", 1, 1000000);
    update("js", "input+1", 1, 1000000);
    let e = setup(
        "method",
        "QtObject {
        property QtObject a: QtObject { id: source; property int n: 1 }
        property QtObject b: QtObject { id: dest; property int n: 0 }
        function run(n) { for (let i=0; i<n; ++i) dest.n = source.n + i; return dest.n }
    }",
    );
    let o = e.create(URL).unwrap();
    let run = |n: f64| e.invoke(&o, "run", &[n.into()]).unwrap().unwrap().number();
    assert_eq!(run(1.), 1.);
    let start = Instant::now();
    assert_eq!(run(1e6), 1e6);
    println!("method 1000000: {:?}", start.elapsed());
    o.destroy();
    drop(o);
    shutdown(e);
    let e = setup("stress", &delegate);
    let mut objects = Vec::new();
    for i in 1..=3000 {
        let o = e.create(URL).unwrap();
        tree(&o, &mut objects);
        o.destroy();
        drop(o);
        if i % 500 == 0 {
            e.poll();
            e.js().collect_garbage();
            let live = objects.iter().filter(|w| w.upgrade().is_some()).count();
            println!("{i} trees: {live}/{} live, JS {} bytes", objects.len(), e.js().heap_bytes());
            assert_eq!(live, 0);
            objects.clear();
        }
    }
    shutdown(e);
}
