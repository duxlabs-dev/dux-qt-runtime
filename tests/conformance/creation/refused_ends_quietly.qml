import QtQuick
import QtQml
Item {
    id: root
    Component { id: c; Item { id: it; required property int n; property int at: 5
        Component.onCompleted: console.log("made", at); Component.onDestruction: console.log("unmade", at)
        Item { Component.onCompleted: console.log("made in"); Component.onDestruction: console.log("unmade in") } } }
    Repeater { id: r; model: 0; delegate: c }
    ListView { id: l; width: 100; height: 100; delegate: c }
    Loader { id: lo; active: false; sourceComponent: c }
    Instantiator { id: ins; active: false; delegate: c }
    function go(what, f) { console.log("--", what); try { f() } catch (e) { console.log(e.message) } }
    property int step: 0
    Timer { interval: 40; repeat: true; running: true; onTriggered: {
        if (step === 0) go("create", () => console.log(c.createObject(root)));
        if (step === 1) go("create with", () => c.createObject(root, { n: 1 }).destroy());
        if (step === 2) go("repeater", () => r.model = 1);
        if (step === 3) go("list", () => { l.model = 1; l.forceLayout() });
        if (step === 4) go("loader", () => lo.active = true);
        if (step === 5) go("instantiator", () => { ins.active = true; });
        if (step === 6) go("incubate", () => { const i = c.incubateObject(root, {}, Qt.Synchronous); console.log(i?.status) });
        if (step === 7) go("away", () => { r.model = 0; l.model = 0; lo.active = false; ins.active = false });
        if (step === 8) Qt.quit();
        step++;
    } }
}
