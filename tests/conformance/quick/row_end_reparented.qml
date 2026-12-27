import QtQuick

// Parts of a row that live elsewhere, guests from elsewhere in a row, and moves made by the handlers themselves.
Window {
    id: win
    width: 100; height: 100; visible: true
    property int source: 1
    Item { id: shelf; property var names: { const o = []; for (let i = 0; i < children.length; i++) o.push(children[i].name); return o.join(" ") } onNamesChanged: console.log("  shelf", names) }
    component Told: Item {
        property string name
        property int s: win.source
        onSChanged: console.log("  s", name, s)
        onParentChanged: console.log("  parent", name, parent ? parent.name ?? "?" : "none")
        onVisibleChanged: console.log("  visible", name, visible)
        Component.onDestruction: console.log("  ends", name, !!parent)
    }
    Told { id: guest; name: "guest"; Told { name: "guest.in" } }
    Told { id: guest2; name: "guest2" }
    ListModel { id: rows; Component.onCompleted: { for (let i = 0; i < 30; i++) append({ n: i }) } }
    ListView {
        id: list
        anchors.fill: parent; model: rows; cacheBuffer: 0; reuseItems: false
        delegate: Item {
            id: row
            required property int n
            readonly property string name: "row" + n
            width: 100; height: 25
            Loader { active: row.n < 5 || row.n > 20; sourceComponent: Item {
                readonly property string name: "in" + row.n
                Told { id: a; name: "a" + row.n; Told { name: "a.in" + row.n } }
                Told { id: b; name: "b" + row.n }
                Component.onCompleted: { if (row.n === 0) a.parent = shelf; if (row.n === 1) a.parent = b; if (row.n === 3) b.parent = list.contentItem }
                Component.onDestruction: {
                    console.log("  handler", row.n)
                    if (row.n === 2) a.parent = shelf
                    if (row.n === 4) { guest.parent = b; b.parent = shelf }
                    if (row.n === 1) guest2.parent = win.contentItem
                }
            } }
        }
    }
    property var steps: [
        ["guests in", () => { guest.parent = list.itemAtIndex(0); guest2.parent = list.itemAtIndex(1) }],
        ["row 0", () => { list.contentY = 26 }],
        ["row 1", () => { list.contentY = 51 }],
        ["row 2", () => { list.contentY = 76 }],
        ["row 3", () => { list.contentY = 101 }],
        ["row 4", () => { list.contentY = 126 }],
        ["far", () => { list.contentY = 600 }],
        ["clear", () => { rows.clear() }],
    ]
    property int n: 0
    Timer {
        interval: 120; running: true; repeat: true
        onTriggered: {
            if (win.n === win.steps.length) { Qt.quit(); return }
            const s = win.steps[win.n++]; console.log("--", s[0]); s[1](); list.forceLayout(); console.log("  returned")
            win.source++
            later.start()
        }
    }
    // Once what left is deleted.
    Timer { id: later; interval: 60; onTriggered: { console.log("  later", shelf.children.length, !!guest.parent, !!guest2.parent, guest.visible); win.source++ } }
}
