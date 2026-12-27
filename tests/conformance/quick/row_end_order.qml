import QtQuick

// What a row that leaves a view tells, and in which order, by all the ways it can leave.
Window {
    id: win
    width: 100; height: 100; visible: true
    component Told: Item {
        property string name
        property int row: -1
        onParentChanged: if (name === "in") console.log("  parent", row, !!parent)
        Component.onDestruction: console.log("  end", row, name)
    }
    ListModel { id: rows; Component.onCompleted: { for (let i = 0; i < 40; i++) append({ n: i }) } }
    Component {
        id: row
        Told {
            id: leaving
            required property int index
            required property int n
            name: "row"; row: n
            width: 100; height: 25
            ListView.onRemove: console.log("  remove", n)
            property QtObject plain: QtObject { Component.onDestruction: console.log("  end", leaving.n, "plain") }
            Told {
                name: "in"; row: leaving.n
                Repeater { model: 2; Told { required property int index; name: "part" + index; row: leaving.n } }
            }
            Loader { sourceComponent: Told { name: "loaded"; row: leaving.n } }
            Told { name: "last"; row: leaving.n; Keys.onPressed: {} Told { name: "last.in"; row: leaving.n } }
        }
    }
    ListView { id: list; anchors.fill: parent; model: rows; delegate: row; cacheBuffer: 0; reuseItems: false }
    property var steps: [
        ["scroll one row", () => { list.contentY = 26 }],
        ["scroll two rows", () => { list.contentY = 76 }],
        ["back", () => { list.contentY = 0 }],
        ["far", () => { list.contentY = 500 }],
        ["remove", () => { rows.remove(21) }],
        ["remove two", () => { rows.remove(20, 2) }],
        ["move away", () => { rows.move(20, 35, 1) }],
        ["another delegate", () => { list.delegate = null }],
        ["again", () => { list.delegate = row }],
        ["clear", () => { rows.clear() }],
    ]
    property int n: 0
    Timer {
        interval: 50; running: true; repeat: true
        onTriggered: {
            if (win.n === win.steps.length) { Qt.quit(); return }
            const s = win.steps[win.n++]; console.log("--", s[0]); s[1](); list.forceLayout(); console.log("  returned")
        }
    }
}
