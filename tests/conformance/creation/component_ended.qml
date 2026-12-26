import QtQuick

// Nothing can be made of a component once the instance it is written in has ended.
Window { id: win; width: 100; height: 100; visible: true
    property var made
    property var kept
    property var parts: []
    function tryAll() { console.log("  kept", kept, kept ? kept.createObject(win.contentItem) !== null : "", "nested", parts[0], parts[0] ? parts[0].createObject(win.contentItem) !== null : "") }
    component Holder: Item { Component { id: hc; Item {} } Component.onCompleted: win.parts.push(hc) }
    Component { id: c; Item { id: r; width: 10; height: 10
        Component { id: own; Item { } }
        Holder {}
        Component.onCompleted: win.kept = own
        Component.onDestruction: win.tryAll()
    } }
    ListView { id: list; anchors.fill: parent; delegate: c }
    Repeater { id: rep; delegate: c }
    Loader { id: loader }
    property var steps: [
        ["list", () => { list.model = 1 }, () => { list.model = 0 }],
        ["repeater", () => { rep.model = 1 }, () => { rep.model = 0 }],
        ["loader", () => { loader.sourceComponent = c }, () => { loader.sourceComponent = null }],
        ["destroy", () => { made = c.createObject(win.contentItem) }, () => { made.destroy() }],
    ]
    property int n: 0
    Timer { interval: 150; repeat: true; running: true; onTriggered: {
        const k = win.n >> 1; if (k === 4) return Qt.quit()
        const s = win.steps[k]
        if (win.n & 1) { console.log(s[0]); Qt.callLater(() => { console.log("   later"); win.tryAll() }) } else { kept = null; parts = [] } s[1 + (win.n & 1)](); if (win.n & 1) { console.log("   -"); tryAll() } win.n++
    } }
}
