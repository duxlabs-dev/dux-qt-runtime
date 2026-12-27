import QtQuick
import "destruction_groups"

// An instance ends with those made in it, each document with its own objects first, and the root last.
Item {
    id: tip
    property int n: 0
    property var made
    Loader { id: l }
    Component { id: inlined2; Item { Mid { } } }
    Component { id: inlined3; Item { NoRoot { } } }
    Component { id: ld; Item { Loader { source: "destruction_groups/Mid.qml" } } }
    readonly property var steps: [
        ["mid destroyed", () => made = Qt.createComponent("destruction_groups/Mid.qml", Component.PreferSynchronous, tip).createObject(tip), () => made.destroy()],
        ["written mid", () => made = inlined2.createObject(tip), () => made.destroy()],
        ["written noroot", () => made = inlined3.createObject(tip), () => made.destroy()],
        ["loader off", () => { l.source = "destruction_groups/Mid.qml" }, () => l.source = ""],
        ["loader in a parent", () => made = ld.createObject(tip), () => made.destroy()],
    ]
    Timer { interval: 40; repeat: true; running: true; onTriggered: {
        const s = tip.steps[tip.n >> 1]
        if (!s) return Qt.quit()
        if (tip.n & 1) console.log(s[0])
        s[1 + (tip.n & 1)](); tip.n++
    } }
}
