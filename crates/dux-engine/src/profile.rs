//! Build with `--features dux-engine/profile-qml`. One summary after each top-level create and one at shutdown.
//! DUX_QML_DETAIL=1 also prints source locations. Counts cover linked QML functions, including scripts as
//! a whole, not closures internal to JavaScript. `us` is the time in the VM, natives included. A guard miss is charged once, to the VM.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fmt::Write;
use std::time::Instant;

use dux_qml::unit::Op;

use crate::link::Doc;

#[derive(Default)]
pub(crate) struct Counts {
    pub native: Cell<u64>,
    pub vm: Cell<u64>,
    /// In the VM, without the functions entered from there.
    nanos: Cell<u64>,
    guards: RefCell<BTreeMap<String, u64>>,
}

thread_local! {
    /// What the functions entered from the running ones took.
    static INNER: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
}

pub(crate) struct Timing<'a>(&'a Counts, Instant);

impl Drop for Timing<'_> {
    fn drop(&mut self) {
        let all = self.1.elapsed().as_nanos() as u64;
        let inner = INNER.with_borrow_mut(|stack| {
            let inner = stack.pop().unwrap_or_default();
            if let Some(outer) = stack.last_mut() {
                *outer += all;
            }
            inner
        });
        self.0.nanos.set(self.0.nanos.get() + all.saturating_sub(inner));
    }
}

impl Counts {
    pub fn enter_vm(&self) -> Timing<'_> {
        self.vm.set(self.vm.get() + 1);
        INNER.with_borrow_mut(|stack| stack.push(0));
        Timing(self, Instant::now())
    }

    pub fn miss(&self, op: &Op) {
        let mut name = format!("{op:?}");
        if let Some(at) = name.find('(') {
            name.truncate(at);
        }
        *self.guards.borrow_mut().entry(name).or_default() += 1;
    }
}

#[derive(Default)]
struct Totals {
    compiled: u64,
    bytecode: u64,
    native: u64,
    vm: u64,
    reasons: BTreeMap<String, (u64, u64)>,
}

pub(crate) fn report<'a>(stage: &str, docs: impl Iterator<Item = &'a Doc>) -> String {
    let mut out = format!("QML profile {stage}\n");
    let detail = std::env::var_os("DUX_QML_DETAIL").is_some();
    let mut totals = BTreeMap::<String, Totals>::new();
    for doc in docs {
        for i in 0..doc.unit().function_count() as u32 {
            let Some(f) = doc.unit().outline(i) else { continue };
            let counts = doc.counts(i);
            let (native, vm) = (counts.native.get(), counts.vm.get());
            let t = totals.entry(format!("{:?}", f.kind)).or_default();
            t.native += native;
            t.vm += vm;
            if doc.unit().program(i).is_some() {
                t.compiled += 1;
                let mut bypass = vm;
                for (op, n) in counts.guards.borrow().iter() {
                    let r = t.reasons.entry(format!("guard {op}")).or_default();
                    r.0 += 1;
                    r.1 += n;
                    bypass = bypass.saturating_sub(*n);
                }
                if bypass > 0 {
                    let r = t.reasons.entry("direct VM entry".into()).or_default();
                    r.0 += 1;
                    r.1 += bypass;
                }
            } else {
                t.bytecode += 1;
                let r = t.reasons.entry(f.rejection.to_string()).or_default();
                r.0 += 1;
                r.1 += vm;
            }
            if detail {
                let _ = writeln!(
                    out,
                    "{}:{}:{} {:?} {} native={native} vm={vm} us={} {} {:?}",
                    doc.url(),
                    f.pos.line,
                    f.pos.column,
                    f.kind,
                    f.name,
                    counts.nanos.get() / 1000,
                    f.rejection,
                    counts.guards.borrow()
                );
            }
        }
    }
    for (kind, t) in totals {
        let _ = writeln!(
            out,
            "{kind} functions native={} vm={} evaluations native={} vm={}",
            t.compiled, t.bytecode, t.native, t.vm
        );
        for (reason, (sites, runs)) in t.reasons {
            let _ = writeln!(out, "  {reason} sites={sites} vm={runs}");
        }
    }
    out
}

#[test]
fn counts_a_failed_guard_once() {
    let engine = crate::Engine::new(crate::engine::tests::Empty);
    let url = "file:///Profile.qml";
    engine.register_embedded(
        "Local",
        "Profile",
        url,
        r#"import QtQml
        QtObject {
            property int x: 2
            property int y: x + 1
            property var array: [x]
            property int count: array.length + 1
        }"#,
    );
    let obj = engine.create(url).unwrap();
    // The native binding for y is deferred until its first read.
    assert_eq!(obj.num(obj.ty().slot(crate::atom::Atom::new("y")).unwrap()), 3.);
    let doc = engine.doc(url).unwrap();
    let text = report("test", std::iter::once(&doc));
    assert!(text.contains("Binding functions native=2 vm=1 evaluations native=1 vm=2"), "{text}");
    assert!(text.contains("array literal sites=1 vm=1"), "{text}");
    assert!(text.contains("guard Load sites=1 vm=1"), "{text}");
    obj.destroy();
    engine.shut_down();
}
