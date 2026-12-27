import QtQuick

// What a loader or a view let go of is still there until the next turn, but its own handlers are over. Not so after
// destroy(): that begins with the next turn.
Item {
    id: root
    component Inner: Item {
        id: inner
        signal sig(int n)
        property int p: 0
        property int q: p * 2
        property bool go: false
        property alias timer: zero
        property alias kid: child
        onSig: n => console.log("  own sig", n)
        onPChanged: console.log("  own p", p)
        onQChanged: console.log("  own q", q)
        onVisibleChanged: console.log("  own visible", visible)
        Timer { id: zero; interval: 0; onTriggered: console.log("  zero") }
        Item { id: child; property int zz: inner.p; onZzChanged: console.log("  child zz", zz); onOpacityChanged: console.log("  child opacity") }
        Connections { target: root; function onTick() { console.log("  inner hears tick") } }
        Component.onDestruction: console.log("  gone")
    }
    signal tick
    Loader { id: loader; active: false; sourceComponent: Inner {} }
    Repeater { id: rep; model: 0; delegate: Inner {} }
    ListView { id: list; width: 100; height: 100; model: 0; delegate: Inner { width: 10; height: 10 } }
    Component { id: comp; Inner {} }
    function use(name, o, drop) {
        console.log("--", name);
        o.sig.connect(n => console.log("  outside sig", n));
        o.pChanged.connect(() => console.log("  outside p"));
        o.timer.start();
        const kid = o.kid;
        drop();
        console.log(" dropped");
        try { o.sig(1) } catch (e) { console.log(e) }
        try { o.p = 5; console.log("  p", o.p, o.q) } catch (e) { console.log(e) }
        try { o.visible = false } catch (e) { console.log(e) }
        try { kid.opacity = 0.5 } catch (e) { console.log(e) }
        root.tick();
    }
    property var steps: [
        () => { loader.active = true; use("loader", loader.item, () => loader.active = false) },
        () => { rep.model = 1; use("repeater", rep.itemAt(0), () => rep.model = 0) },
        () => { list.model = 1; list.forceLayout(); use("list", list.itemAtIndex(0), () => { list.model = 0; list.forceLayout() }) },
        () => { use("destroy", comp.createObject(root), () => {}) ; const o = comp.createObject(root); use("destroy", o, () => o.destroy()) },
    ]
    property int n: 0
    Timer { interval: 40; running: true; repeat: true; onTriggered: { if (root.n === root.steps.length) { Qt.quit(); return } root.steps[root.n++](); } }
}
