import QtQuick

// Parts of an instance that are destroyed on their own: only what was made within them is told.
Window { id: win; width: 100; height: 100; visible: true
    component Told: Item { property string name; Component.onDestruction: console.log("  ", name) }
    component L2: Told { property QtObject h: Told { name: "L2 prop" } Component.onDestruction: console.log("   L2 root"); Told { name: "L2 child" } }
    Component { id: guest; Told { name: "guest" } }
    Component { id: c; Item { Component.onDestruction: console.log("   row")
        property Item a: Item { Component.onDestruction: console.log("   a"); Item { Component.onDestruction: console.log("   a.in") } Told { name: "a.told"; Component.onDestruction: console.log("   a.told in D") } }
        property Item b: L2 { name: "b"; Component.onDestruction: console.log("   b in D"); Item { Component.onDestruction: console.log("   b.in") } Told { name: "b.told" } }
        property Item d: Item { Component.onDestruction: console.log("   d"); Component.onCompleted: guest.createObject(this) }
        property Item e: Item { Repeater { model: 2; Told { name: "e.rep" } } Loader { sourceComponent: Told { name: "e.load" } } }
        property Item f: Item { Component.onDestruction: console.log("   f") }
    } }
    property var o
    property var steps: [
        ["a", () => o.a.destroy()], ["b", () => o.b.destroy()], ["d", () => o.d.destroy()], ["e", () => o.e.destroy()],
        ["f", () => { o.f.parent = null; o.f.destroy() }], ["row", () => o.destroy()]]
    property int n: 0
    Component.onCompleted: o = c.createObject(contentItem)
    Timer { interval: 60; repeat: true; running: true; onTriggered: { if (n === steps.length) return Qt.quit(); console.log(steps[n][0]); steps[n++][1]() } }
}
