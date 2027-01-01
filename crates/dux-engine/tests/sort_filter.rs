//! What handlers do to a `SortFilterProxyModel` while it or its source is in the middle of a change.
//!
//! Qt 6 ends some of these with rows that don't fit or have no row of the source behind them, and keeps them. Here the
//! end is always what a new proxy would show. The cases that Qt ends right as well are in the conformance corpus.

use std::sync::Arc;

use dux_engine::{Engine, Error, Source};
use dux_qml::unit::Unit;

mod common;
use common::Root;

struct Text;

impl Source for Text {
    fn unit(&self, url: &str) -> Result<Arc<Unit>, Vec<Error>> {
        Ok(Arc::new(dux_qml::compile(url, TEXT).unwrap()))
    }
}

const TEXT: &str = r#"
import QtQml
import QtQml.Models
QtObject {
    id: root
    property string wrong: "the script didn't end"
    property Component listed: ListModel {}
    property Component proxied: SortFilterProxyModel {}
    property Component ranged: RangeFilter { roleName: "n" }
    property Component fickle: FunctionFilter {
        property int least: 0
        function filter(n: int): bool { if (least === 0) { least = 3; invalidate() } return n >= least }
    }
    property Component shownBy: DelegateModel { delegate: QtObject {} }

    function shown(p) { const all = []; for (let i = 0; i < p.rowCount(); i++) all.push(p.data(p.index(i, 0), 0)); return `${all.length}: ${all}` }
    function source(all) { const m = listed.createObject(root); for (const n of all) m.append({ n: n }); return m }
    // What a view shows that only hears of changes.
    function follow(p) {
        const own = []
        const read = i => p.data(p.index(i, 0), 0)
        const all = () => { own.length = 0; for (let i = 0; i < p.rowCount(); i++) own.push(read(i)) }
        all()
        p.rowsRemoved.connect((q, a, b) => own.splice(a, b - a + 1))
        p.rowsInserted.connect((q, a, b) => { for (let i = a; i <= b; i++) own.splice(i, 0, read(i)) })
        p.dataChanged.connect((a, b) => { for (let i = a.row; i <= b.row; i++) own[i] = read(i) })
        p.layoutChanged.connect(all)
        p.modelReset.connect(all)
        return { own: own, real: shownBy.createObject(root, { model: p }) }
    }
    function proxy(m, f) { const p = proxied.createObject(root); p.filters = [f]; if (m) p.model = m; return p }
    function expect(title, p, view, right) {
        const now = shown(p), seen = `${view.own.length}: ${view.own}`
        if (now !== right || seen !== right || view.real.count !== p.rowCount())
            wrong += `${title}: ${now}; seen ${seen}; in a view ${view.real.count}; right ${right}\n`
    }
    function check(title, p, f, view) { expect(title, p, view, shown(proxy(p.model, f))) }
    // Also later changes have to find the right rows.
    function goOn(title, p, f, view) {
        check(title, p, f, view)
        p.model.append({ n: 99 }); check(title + ", one more", p, f, view)
        p.model.remove(0); check(title + ", one less", p, f, view)
        f.minimum = 2; check(title + ", another filter", p, f, view)
    }
    function during(title, signal, hook, act, joins) {
        const m = source([0, 1, 2, 3, 4, 5, 6, 7, 8, 9]), f = ranged.createObject(root), p = proxy(joins ? null : m, f)
        const view = follow(p)
        let done = false
        m[signal].connect(() => { if (!done) { done = true; hook(m, p, f) } })
        act(m)
        if (!done) wrong += `${title} in ${signal}: not reached\n`
        goOn(`${title} in ${signal}`, p, f, view)
    }
    Component.onCompleted: {
        wrong = ""
        const hooks = {
            "stricter": (m, p, f) => f.minimum = 5,
            "invalidate": (m, p) => p.invalidate(),
            "remove more": m => m.remove(0, 3),
            "another source": (m, p) => p.model = source([7, 1, 8]),
        }
        const acts = {
            rowsRemoved: m => m.remove(4, 2),
            rowsInserted: m => m.insert(5, [{ n: 90 }, { n: 1 }]),
        }
        for (const signal in acts) {
            for (const title in hooks) during(title, signal, hooks[title], acts[signal])
            during("first source", signal, (m, p) => p.model = m, acts[signal], true)
        }

        // The proxy is in the middle of its own change.
        let f = ranged.createObject(root), p = proxy(source([1, 5, 2, 6]), f), view = follow(p)
        p.rowsRemoved.connect(() => f.minimum = 100)
        f.minimum = 3
        expect("stricter while rows go", p, view, "0: ")

        // The rows go before the source loses its own.
        const first = source([1, 2, 3]), second = source([7, 8])
        f = ranged.createObject(root); p = proxy(first, f); view = follow(p)
        p.rowsRemoved.connect(() => p.model = second)
        first.remove(1)
        expect("another source while rows go", p, view, "2: 7,8")

        const m = source([1, 5, 2, 6])
        f = fickle.createObject(root, { least: 1 }); p = proxy(m, f); view = follow(p)
        f.least = 0
        m.setProperty(0, "n", 4)
        expect("a filter that changes itself", p, view, "3: 4,5,6")

        // A proxy that only filters when it is asked to, and one that shows its rows.
        const own = source([1, 2, 3, 4])
        f = ranged.createObject(root, { minimum: 3 }); p = proxy(own, f); view = follow(p)
        const outer = proxy(p, ranged.createObject(root)), outerView = follow(outer)
        p.dynamicSortFilter = false
        let written = false
        own.rowsInserted.connect(() => { written = true; own.setProperty(0, "n", 7) })
        own.append({ n: 8 })
        expect("a value for a static proxy", p, view, "3: 3,4,8")
        if (!written) wrong += "no value was written\n"
        p.invalidate()
        expect("invalidated", p, view, "4: 7,3,4,8")
        expect("a proxy on it", outer, outerView, "4: 7,3,4,8")
    }
}"#;

#[test]
fn changes_under_way_end_as_a_new_proxy_would() {
    let e = Engine::new(Text);
    let root = Root(e.create("file:///Main.qml").unwrap());
    let wrong = root.ty().slot(dux_engine::Atom::new("wrong")).unwrap();
    assert_eq!(&*root.string(wrong), "");
}
