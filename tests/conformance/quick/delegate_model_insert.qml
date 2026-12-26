import QtQuick
Item {
    id: root
    ListModel { id: lm; ListElement { n: 1 } ListElement { n: 2 } }
    DelegateModel {
        id: dm; model: lm
        delegate: Item { required property int n; property int idx: DelegateModel.itemsIndex; property bool un: DelegateModel.isUnresolved
            onUnChanged: console.log("unresolved", un, n)
            Component.onDestruction: console.log("gone", n) }
        groups: DelegateModelGroup { id: g; name: "g" }
    }
    Repeater { id: r; model: dm; onItemAdded: (i, o) => console.log("added", i, o.n); onItemRemoved: (i, o) => console.log("removed", i) }
    function s(what, f) { console.log("--", what); try { f() } catch (e) { console.log(e) } }
    function p() { let a = []; for (let i = 0; i < dm.items.count; i++) { let e = dm.items.get(i); a.push(e.model.n + ":" + e.isUnresolved + ":" + e.itemsIndex + ":" + e.groups + ":" + e.model.index) } console.log(dm.count, dm.items.count, g.count, a.join(" ")) }
    Timer { interval: 100; running: true; onTriggered: root.go() }
    function go() {
        p()
        s("insert end", () => dm.items.insert({n: 10})); p()
        s("insert 0", () => dm.items.insert(0, {n: 11})); p()
        s("insert g", () => dm.items.insert(1, {n: 12}, "g")); p()
        s("insert groups", () => dm.items.insert(1, {n: 13}, ["items", "g"])); p()
        s("insert bad", () => dm.items.insert(99, {n: 13})); p()
        s("insert no", () => dm.items.insert(1)); p()
        s("insert num", () => dm.items.insert(5)); p()
        s("create", () => { let o = dm.items.create(0, {n: 14}); console.log(o.n, o.un) }); p()
        s("resolve", () => dm.items.resolve(0, 3)); p()
        s("resolve bad", () => dm.items.resolve(0, 77)); p()
        s("resolve rev", () => dm.items.resolve(2, 1)); p()
        s("model insert", () => lm.insert(0, {n: 3})); p()
        s("model remove", () => lm.remove(1)); p()
        s("remove", () => dm.items.remove(0)); p()
        s("item", () => console.log(r.itemAt(0)?.n, r.itemAt(1)?.n, r.count))
        Qt.quit()
    }
}
