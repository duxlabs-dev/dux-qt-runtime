import QtQuick

// Handlers of a leaving row that change the view, the model or another row.
Window {
    id: win
    width: 100; height: 100; visible: true
    property string act: ""
    ListModel { id: rows; Component.onCompleted: { for (let i = 0; i < 40; i++) append({ n: i }) } }
    Loader { id: aside; active: true; sourceComponent: Item { Component.onDestruction: console.log("  aside ends") } }
    ListView {
        id: list
        anchors.fill: parent; model: rows; cacheBuffer: 0; reuseItems: false
        delegate: Item {
            id: row
            required property int n
            required property int index
            property bool marked: false
            onMarkedChanged: console.log("  marked", n)
            width: 100; height: 25
            Component.onCompleted: console.log("  new", n)
            Component.onDestruction: {
                console.log("  ends", n, index)
                const act = win.act; win.act = ""
                if (act === "append") rows.append({ n: 100 + n })
                if (act === "remove") rows.remove(30)
                if (act === "scroll") list.contentY += 25
                if (act === "mark") { const o = list.itemAtIndex(index + 1); if (o) o.marked = true }
                if (act === "aside") aside.active = false
                if (act === "current") list.currentIndex = index + 2
                if (act) console.log("  did", act, rows.count, list.contentY)
            }
        }
    }
    property var steps: [["append", 26], ["mark", 51], ["aside", 76], ["remove", 101], ["current", 126], ["scroll", 176], ["mark", 400], ["none", 30]]
    property int n: 0
    Timer {
        interval: 60; running: true; repeat: true
        onTriggered: {
            if (win.n === win.steps.length) { Qt.quit(); return }
            const s = win.steps[win.n++]; console.log("--", s[0]); win.act = s[0] === "none" ? "" : s[0]; list.contentY = s[1]; list.forceLayout()
            console.log("  returned", list.contentY, list.currentIndex)
        }
    }
}
