import QtQuick
Item {
    id: root
    ListModel { id: lm; ListElement { n: 1; t: "a" } ListElement { n: 2; t: "b" } }
    ListModel { id: lm2; ListElement { n: 50; t: "x" } }
    DelegateModel {
        id: dm; model: lm
        delegate: Item { required property int n; required property string t; required property int index; property bool un: DelegateModel.isUnresolved; property int ix: DelegateModel.itemsIndex
            property var tag: n
            onUnChanged: console.log(tag, "unresolved", un)
            onNChanged: console.log(tag, "n", n)
            onTChanged: console.log(tag, "t", t)
            onIndexChanged: console.log(tag, "i", index)
            onIxChanged: console.log(tag, "ix", ix)
            Component.onDestruction: console.log(tag, "gone") }
        groups: DelegateModelGroup { id: g; name: "g" }
        items.onChanged: (r, i) => { let f = a => { let o = []; for (let i = 0; i < a.length; i++) o.push(a[i].index + "+" + a[i].count + (a[i].moveId === undefined ? "" : "m")); return o.join() }; console.log("changed -", f(r), "+", f(i)) }
    }
    Repeater { id: r; model: dm; onItemAdded: (i, o) => console.log("added", i, o.n); onItemRemoved: (i, o) => console.log("removed", i, o?.n) }
    function s(what, f) { console.log("--", what); try { f() } catch (e) { console.log(e) } }
    function p() { let a = []; for (let i = 0; i < dm.items.count; i++) { let e = dm.items.get(i); a.push(e.model.n + e.model.t + ":" + e.isUnresolved + ":" + e.model.index + ":" + r.itemAt(i)?.tag) } console.log(dm.count, r.count, a.join(" ")) }
    Timer { interval: 100; running: true; onTriggered: root.go() }
    function go() {
        p()
        s("insert", () => dm.items.insert({n: 5, t: "q"})); p()
        s("resolve 2 0", () => dm.items.resolve(2, 0)); p()
        s("append", () => lm.append({n: 3, t: "c"})); p()
        s("insert", () => dm.items.insert({n: 6, t: "r"})); p()
        s("resolve 3 2", () => dm.items.resolve(3, 2)); p()
        s("insert", () => dm.items.insert(1, {n: 7, t: "s"})); p()
        s("resolve 1 2", () => dm.items.resolve(1, 2)); p()
        s("append", () => lm.append({n: 4, t: "d"})); p()
        s("set", () => lm.setProperty(1, "t", "changed")); p()
        s("insert", () => dm.items.insert(1, {n: 8, t: "u"}, "g")); p()
        s("groups", () => { dm.items.addGroups(3, 1, "g"); console.log(g.count) }); p()
        s("resolve", () => { dm.items.resolve(1, 4); console.log(dm.items.get(3).groups) }); p()
        s("remove", () => lm.remove(3)); p()
        Qt.quit()
    }
}
