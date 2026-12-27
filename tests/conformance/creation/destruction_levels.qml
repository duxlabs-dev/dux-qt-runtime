import QtQuick

// The root of an instance is one of each document its type builds on. What ends it decides which of them ends first.
Window {
    id: win; width: 100; height: 100; visible: true
    component Told: Item { property string name; Component.onDestruction: console.log("  ", name) }
    component P: QtObject { property string name; Component.onDestruction: console.log("  ", name) }
    component L1: Item { Component.onDestruction: console.log("   L1 root"); property QtObject h1: P { name: "L1 prop" } Told { name: "L1 child" } }
    component L2: L1 { Component.onDestruction: console.log("   L2 root"); property QtObject h2: P { name: "L2 prop" } Told { name: "L2 child" } }
    component L3: L2 { Component.onDestruction: console.log("   L3 root"); property QtObject h3: P { name: "L3 prop" } Told { name: "L3 child" } }
    component L4: L3 { Component.onDestruction: console.log("   L4 root"); property QtObject h4: P { name: "L4 prop" } Told { name: "L4 child" } }
    Component { id: d1; L1 { property QtObject h: P { name: "D prop" } Told { name: "D child" } } }
    Component { id: d2; L2 { property QtObject h: P { name: "D prop" } Told { name: "D child" } } }
    Component { id: d3; L3 { property QtObject h: P { name: "D prop" } Told { name: "D child" } } }
    Component { id: d4; L4 { property QtObject h: P { name: "D prop" } Told { name: "D child" } } }
    Component { id: d4s; L4 { } }
    Component { id: holder; Item { id: ho; Component.onDestruction: console.log("   holder"); Component.onCompleted: win.c.createObject(ho) } }
    ListView { id: list; anchors.fill: parent }
    Loader { id: loader }
    property var made
    property var c: null
    property var all: [["1", d1], ["2", d2], ["3", d3], ["4", d4], ["4s", d4s]]
    property var steps: [
        ["list", () => { list.delegate = c; list.model = 1 }, () => { list.model = 0 }],
        ["loader", () => { loader.sourceComponent = c }, () => { loader.sourceComponent = null }],
        ["destroy", () => { made = c.createObject(win.contentItem) }, () => { made.destroy() }],
        ["guest", () => { made = holder.createObject(win.contentItem) }, () => { made.destroy() }],
    ]
    property int n: 0
    Timer { interval: 60; repeat: true; running: true; onTriggered: {
        const at = win.n >> 1, k = Math.floor(at / 4); if (k === all.length) return Qt.quit()
        win.c = all[k][1]; const s = win.steps[at % 4]
        if (win.n & 1) console.log(all[k][0], s[0]); s[1 + (win.n & 1)](); if (win.n & 1) console.log("   -"); win.n++
    } }
}
