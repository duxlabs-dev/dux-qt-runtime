import QtQuick
import QtQml.Models

// What a view is told decides whether its rows are out of it when their handlers run: not when it gets another model.
Window { id: win; width: 100; height: 100; visible: true
    property bool quiet: false
    function say(...a) { if (!quiet) console.log("  ", ...a) }
    Component { id: c; Rectangle { id: r; required property int index; property int at; Component.onCompleted: at = index; width: 50; height: 50; implicitWidth: 50; implicitHeight: 50
        onVisibleChanged: say("visible", at, visible, !!parent); onParentChanged: if (!parent) say("parent", at)
        Component.onDestruction: say("ends", at, visible, !!parent)
    } }
    ListModel { id: lm } ListModel { id: other; ListElement { q: 1 } }
    function fill(n) { lm.clear(); for (let i = 0; i < n; i++) lm.append({ q: i }) }
    Item { id: hold; width: 100; height: 100 }
    Component { id: list; ListView { anchors.fill: parent; delegate: c; cacheBuffer: 0; model: lm } }
    Component { id: grid; GridView { anchors.fill: parent; delegate: c; cacheBuffer: 0; cellWidth: 50; cellHeight: 50; model: lm } }
    Component { id: path; PathView { anchors.fill: parent; delegate: c; pathItemCount: 3; path: Path { startX: 0; PathLine { x: 100; y: 0 } } model: lm } }
    Component { id: rep; Item { property alias model: rr.model; property alias delegate: rr.delegate; Repeater { id: rr; delegate: c; model: lm } } }
    Component { id: inst; Item { property alias model: ii.model; property alias delegate: ii.delegate; property alias active: ii.active; Instantiator { id: ii; delegate: c; model: lm; onObjectAdded: (i, o) => { o.parent = win.contentItem } } } }
    Component { id: dm; ListView { anchors.fill: parent; cacheBuffer: 0; model: DelegateModel { model: lm; delegate: c } } }
    property var kinds: [["list", list], ["grid", grid], ["path", path], ["repeater", rep], ["instantiator", inst], ["delegate model", dm]]
    property var v
    property var ops: [
        ["remove", () => lm.remove(1)],
        ["scroll", () => { if (v.contentY !== undefined) v.contentY = 120; else if (v.offset !== undefined) v.offset = 2.5 }],
        ["clear", () => lm.clear()],
        ["other model", () => { v.model = other }],
        ["model null", () => { v.model = null }],
        ["delegate", () => { if (v.delegate !== undefined) v.delegate = null }],
        ["set", () => { v.model = [1, 2] }],
    ]
    property int n: 0
    function lay() { if (v && v.forceLayout) v.forceLayout() }
    Timer { interval: 30; repeat: true; running: true; onTriggered: {
        const at = Math.floor(win.n / 3), k = Math.floor(at / ops.length); if (k === kinds.length) { quiet = true; return Qt.quit() }
        const s = win.ops[at % ops.length]
        switch (win.n++ % 3) {
        case 0: quiet = true; if (v) v.destroy(); fill(6); v = kinds[k][1].createObject(hold); lay(); break
        case 1: quiet = false; console.log(kinds[k][0], s[0]); s[1](); console.log("   -"); lay(); break
        case 2: quiet = false; break
        }
    } }
    property int seconds: 9
}
