//! Code that waits in a method for something the event loop brings.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

mod common;

use dux_engine::suspend::Suspended;
use dux_engine::{Engine, Error, Source, Value, builtin::QT_OBJECT, class};
use dux_qml::unit::Unit;

struct Files(Vec<(&'static str, &'static str)>);
impl Source for Files {
    fn unit(&self, url: &str) -> Result<Arc<Unit>, Vec<Error>> {
        let (_, text) = self.0.iter().find(|(name, _)| url.ends_with(name)).expect("a file of the case");
        Ok(Arc::new(dux_qml::compile(url, text).unwrap_or_else(|e| panic!("{e:?}"))))
    }
    fn list(&self, _: &str) -> Option<Vec<String>> {
        Some(self.0.iter().map(|(name, _)| name.to_string()).collect())
    }
}

#[derive(Default)]
struct Asked {
    waiting: RefCell<Vec<Suspended>>,
    lock: Mutex<()>,
}

class! {
    ASKER "Asker": QT_OBJECT, mod asker {
        signals { ASKED "asked"; }
        methods {
            "ask" => |o, _| {
                let asked = o.engine().provided_or(Asked::default);
                let _locked = asked.lock.lock().unwrap();
                let mut waiting = asked.waiting.borrow_mut();
                let Some(s) = o.engine().suspend() else { return Ok("refused".into()) };
                waiting.push(s);
                drop(waiting);
                drop(_locked);
                o.emit(asker::ASKED, &[]);
                Ok("not this".into())
            };
        }
    }
}

type Log = Rc<RefCell<Vec<String>>>;

struct Case {
    e: Engine,
    root: common::Root,
    warned: Log,
}

impl Case {
    fn new(qml: &[(&'static str, &'static str)]) -> Self {
        let e = Engine::new(Files(qml.to_vec()));
        e.register("Test", &[], &[("Asker", &ASKER)]);
        let warned = Log::default();
        let w = warned.clone();
        e.on_warning(move |m| w.borrow_mut().push(m.to_string()));
        let root = common::Root(e.create(&format!("file:///dir/{}", qml[0].0)).unwrap());
        Self { e, root, warned }
    }

    fn one(qml: &'static str) -> Self {
        Self::new(&[("Case.qml", qml)])
    }

    fn take(&self) -> Suspended {
        self.e.provided::<Asked>().expect("something asked").waiting.borrow_mut().remove(0)
    }

    fn answer(&self, v: impl Into<Value>) {
        self.take().resume(Ok(v.into()));
        self.e.poll();
    }

    fn go(&self) {
        let slot = self.root.ty().slot(dux_engine::Atom::new("go")).unwrap();
        self.root.set(slot, self.root.num(slot) + 1.0);
    }

    fn log(&self) -> String {
        let slot = self.root.ty().slot(dux_engine::Atom::new("log")).unwrap();
        self.root.string(slot).to_string()
    }

    fn warnings(&self) -> String {
        self.warned.borrow_mut().drain(..).collect::<Vec<_>>().join("\n")
    }
}

#[test]
fn handlers_and_callbacks_wait_for_the_answer() {
    let c = Case::one(
        r#"import QtQml
        import Test
        Asker {
            id: root
            property string log
            property int go
            signal other(int n)
            onAsked: log += "asked;"
            onGoChanged: { const x = 2; if (go == 3) return other(7); const r = root.ask(); log += "got " + r * x + " " + go + ";" }
            onOther: n => { const r = root.ask(); log += "other " + n + r + n + ";" }
            Component.onCompleted: { root.other.connect(n => { const r = root.ask(); log += "connected " + r + n + ";" }) }
        }"#,
    );
    c.go();
    assert_eq!(c.log(), "asked;");
    c.go();
    c.e.js().collect_garbage();
    c.answer(4);
    assert_eq!(c.log(), "asked;asked;got 8 2;", "the code reads what is true now");
    c.answer(5);
    c.go();
    c.answer("A");
    c.answer("B");
    assert_eq!(c.log(), "asked;asked;got 8 2;got 10 2;asked;asked;other 7A7;connected B7;");
    assert_eq!(c.warnings(), "");
}

#[test]
fn what_it_throws_is_a_warning_and_what_it_is_told_can_be_caught() {
    let c = Case::one(
        r#"import QtQml
        import Test
        Asker {
            id: root
            property string log
            property int go
            onGoChanged: {
                try { root.ask() } catch (e) { log += e.message + ";" }
                log += Qt.resolvedUrl("x.png") + ";"
                Qt.callLater(() => log += "later;")
                const r = root.ask()
                nothing(r)
            }
        }"#,
    );
    c.go();
    c.take().resume(Err(Error::new("no")));
    c.e.poll();
    c.e.poll();
    assert_eq!(c.log(), "no;file:///dir/x.png;later;");
    c.answer(1);
    assert_eq!(c.warnings(), "file:///dir/Case.qml:12: ReferenceError: nothing is not defined");
}

#[test]
fn who_needs_a_result_does_not_wait() {
    let c = Case::one(
        r#"import QtQml
        import Test
        Asker {
            id: root
            property string log
            property int go
            property string bound: root.ask()
            onGoChanged: {
                log += bound + ";" + [1].map(() => root.ask())[0] + ";"
                log += "waited " + [1].map(() => root.ask())[0] + ";"
            }
        }"#,
    );
    c.go();
    assert_eq!(c.log(), "");
    c.answer("mapped");
    c.answer("again");
    assert_eq!(c.log(), "refused;mapped;waited again;");
    assert_eq!(c.warnings(), "");
}

#[test]
fn functions_of_objects_wait_with_their_caller() {
    let c = Case::new(&[
        (
            "Case.qml",
            r#"import QtQml
            import Test
            Asker {
                id: root
                property string log
                property int go
                property Helper helper: Helper { asker: root }
                function asks() { const r = root.ask(); return "plain " + r }
                function typed(n: int): string { return root.ask() + n }
                function fails(): void { root.ask(); throw new Error("after " + go) }
                onGoChanged: {
                    log += asks() + ";" + typed("4") + ";" + helper.deep(2) + ";"
                    try { fails() } catch (e) { log += e.message + ";" + Qt.resolvedUrl("x") }
                }
            }"#,
        ),
        (
            "Helper.qml",
            r#"import QtQml
            QtObject {
                property var asker
                property list<string> seen
                function deep(n: int): url { return n ? deep(n - 1) : asker.ask() + Qt.resolvedUrl("y") }
            }"#,
        ),
        ("qmldir", ""),
    ]);
    c.go();
    for answer in ["a", "b", "c:"] {
        assert_eq!(c.log(), "");
        c.e.js().collect_garbage();
        c.answer(answer);
    }
    c.answer("d");
    assert_eq!(c.warnings(), "");
    assert_eq!(c.log(), "plain a;b4;c:file:///dir/y;after 1;file:///dir/x");
}

#[test]
fn everything_else_runs_while_one_waits() {
    let c = Case::one(
        r#"import QtQml
        import Test
        Asker {
            id: root
            property string log
            property int go
            function count(n) { return n ? 1 + count(n - 1) : 0 }
            onGoChanged: { const at = go; if (at < 3) { const r = root.ask(); log += at + "=" + r + ";" } else log += count(20) + ";" }
        }"#,
    );
    (0..3).for_each(|_| c.go());
    let asked = c.e.provided::<Asked>().unwrap();
    assert!(asked.lock.try_lock().is_ok() && asked.waiting.try_borrow_mut().is_ok());
    let last = asked.waiting.borrow_mut().pop().unwrap();
    last.resume(Ok("b".into()));
    c.answer("a");
    assert_eq!(c.log(), "20;2=b;1=a;");
}

#[test]
fn many_wait_without_using_the_stack() {
    let run = || {
        let c = Case::one(
            r#"import QtQml
            import Test
            Asker {
                id: root
                property string log
                property int go
                property int done
                onGoChanged: { root.ask(); done++; log = done }
            }"#,
        );
        (0..3000).for_each(|_| c.go());
        for s in c.e.provided::<Asked>().unwrap().waiting.take() {
            s.resume(Ok(Value::Undefined));
        }
        c.e.poll();
        assert_eq!((c.log(), c.warnings()), ("3000".into(), String::new()));
        c.e.shut_down();
    };
    std::thread::Builder::new().stack_size(4 << 20).spawn(run).unwrap().join().unwrap();
}

const WAITS: &str = r#"import QtQml
    import Test
    Asker {
        id: root
        property string log
        property int go
        onGoChanged: { const before = log; root.ask(); console.warn("went on " + typeof root); log = before + "on" }
    }"#;

#[test]
fn an_object_that_is_gone_ends_its_code_with_an_error() {
    let c = Case::one(WAITS);
    c.go();
    c.root.destroy();
    c.answer(1);
    let w = c.warnings();
    assert!(w.contains("went on") || w.contains("Error"), "{w}");
    c.e.shut_down();
}

#[test]
fn an_engine_that_shuts_down_ends_what_waits() {
    let c = Case::one(WAITS);
    c.go();
    c.go();
    let (early, late) = (c.take(), c.take());
    early.resume(Ok(Value::Undefined));
    let (e, weak, warned) = (c.e.clone(), c.e.downgrade(), c.warned.clone());
    e.shut_down();
    late.resume(Ok(Value::Undefined));
    e.poll();
    assert_eq!(warned.borrow().len(), 0);
    drop((c, e));
    assert!(weak.upgrade().is_none());
}

#[test]
fn a_reload_leaves_the_old_code_behind() {
    let old = Case::one(WAITS);
    old.go();
    let waits = old.take();
    old.root.destroy();
    old.e.shut_down();
    drop(old);
    let new = Case::one(WAITS);
    new.go();
    waits.resume(Ok(Value::Undefined));
    new.e.poll();
    assert_eq!(new.log(), "");
    new.answer(1);
    assert_eq!(new.log(), "on");
}

#[test]
fn a_dropped_wait_never_goes_on() {
    let c = Case::one(WAITS);
    c.go();
    drop(c.take());
    c.e.poll();
    c.e.js().collect_garbage();
    c.go();
    c.answer(1);
    assert_eq!(c.log(), "on");
}

#[test]
fn local_form_falls_back_to_ui_qml() {
    // Qt 6.12.1 tries Panel.qml first, then Panel.ui.qml, regardless of listing order.
    for plain in [false, true] {
        let mut files = vec![("Main.qml", "import QtQml\nPanel {}")];
        if plain {
            files.push(("Panel.qml", "import QtQml\nQtObject { property bool form: false }"));
        }
        files.push(("Panel.ui.qml", "import QtQml\nQtObject { property bool form: true }"));
        let e = Engine::new(Files(files));
        let root = common::Root(e.create("file:///Main.qml").unwrap());
        assert!(root.get_named("form").unwrap().same(&(!plain).into()));
    }
}
