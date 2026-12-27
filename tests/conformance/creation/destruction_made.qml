import QtQuick

// What a handler makes while its object ends has an end too, however long that goes on.
Window { id: win; width: 100; height: 100; visible: true
    property int left: 0
    property var made
    // Each makes the next one inside itself, inside its parent, or by a component of its own document.
    Component { id: inself; Item { id: a; property int k: 0; Component.onDestruction: { console.log("   inself", k, String(a.parent !== null)); if (win.left-- > 0) { const o = inself.createObject(a, { k: k + 1 }); console.log("     made", o !== null) } } } }
    Component { id: beside; Item { id: b; property int k: 0; Component.onDestruction: { console.log("   beside", k); console.log("     in", String(b.parent)); if (b.parent && win.left-- > 0) beside.createObject(b.parent, { k: k + 1 }) } } }
    Component { id: inner; Item { id: c; Component.onDestruction: { console.log("   inner"); const o = own.createObject(c); console.log("     made", o !== null) }
        Component { id: own; Item { id: d; Component.onDestruction: { console.log("   own"); if (win.left-- > 0) { const o = own.createObject(c); console.log("     made", o !== null) } } } } } }
    Component { id: held; Item { id: h; Component.onDestruction: console.log("   held"); Component.onCompleted: beside.createObject(h) } }
    Component { id: helds; Item { id: h2; Component.onDestruction: console.log("   helds"); Component.onCompleted: inself.createObject(h2) } }
    Component { id: objs; QtObject { id: q; property int k: 0; Component.onDestruction: { console.log("   obj", k); if (win.left-- > 0) objs.createObject(q, { k: k + 1 }) } } }
    ListView { id: list; anchors.fill: parent }
    Loader { id: loader }
    property var c: null
    property var all: [["inself", inself], ["beside", beside], ["inner", inner], ["held", held], ["helds", helds], ["objs", objs]]
    property var steps: [
        ["list", () => { list.delegate = c; list.model = 1 }, () => { list.model = 0 }],
        ["loader", () => { loader.sourceComponent = c }, () => { loader.sourceComponent = null }],
        ["destroy", () => { made = c.createObject(win.contentItem) }, () => { made.destroy() }],
    ]
    property int n: 0
    Timer { interval: 60; repeat: true; running: true; onTriggered: {
        const at = win.n >> 1, k = Math.floor(at / 3); if (k === all.length) return Qt.quit()
        if (k === 5 && at % 3 < 2) { win.n++; return }
        win.c = all[k][1]; const s = win.steps[at % 3]
        if (win.n & 1) { win.left = 4; console.log(all[k][0], s[0]); Qt.callLater(() => console.log("   later")) } s[1 + (win.n & 1)](); if (win.n & 1) console.log("   -"); win.n++
    } }
}
