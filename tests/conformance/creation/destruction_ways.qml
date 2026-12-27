import QtQuick

// The order in an instance whose root is one of another component, or isn't, by what ends it.
Window {
    id: win; width: 100; height: 100; visible: true
    component Told: Item { property string name; Component.onDestruction: console.log("  ", name) }
    Component { id: rooted
        Told { id: top; name: "row"
            property QtObject plain: QtObject { Component.onDestruction: console.log("  ", "plain") }
            Told { name: "in"; Repeater { model: 2; Told { name: "part" } } }
            Loader { sourceComponent: Told { name: "loaded" } }
            Told { name: "last"; Told { name: "last.in" } }
            Item { Component.onDestruction: console.log("  ", "own item") }
        } }
    Component { id: bare
        Item { width: 100; height: 100
            Component.onDestruction: console.log("  ", "root")
            Told { name: "in"; Repeater { model: 2; Told { name: "part" } } }
            Loader { sourceComponent: Told { name: "loaded" } }
            Told { name: "last"; Told { name: "last.in" } }
            Item { Component.onDestruction: console.log("  ", "own item") }
        } }
    ListView { id: list; anchors.fill: parent }
    Repeater { id: rep }
    Loader { id: loader }
    Instantiator { id: inst; active: false }
    property var made
    property var c: null
    property var steps: [
        ["list", () => { list.delegate = c; list.model = 1 }, () => { list.model = 0 }],
        ["repeater", () => { rep.delegate = c; rep.model = 1 }, () => { rep.model = 0 }],
        ["loader", () => { loader.sourceComponent = c }, () => { loader.sourceComponent = null }],
        ["instantiator", () => { inst.delegate = c; inst.active = true }, () => { inst.active = false }],
        ["destroy", () => { made = c.createObject(win.contentItem) }, () => { made.destroy() }],
    ]
    property int n: 0
    Timer { interval: 40; repeat: true; running: true; onTriggered: {
        const at = win.n >> 1; if (at === 10) return Qt.quit()
        win.c = at < 5 ? rooted : bare; const s = win.steps[at % 5]
        if (win.n & 1) console.log(at < 5 ? "rooted" : "bare", s[0]); s[1 + (win.n & 1)](); win.n++
    } }
}
