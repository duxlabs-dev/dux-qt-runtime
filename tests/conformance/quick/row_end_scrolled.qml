import QtQuick

// Where a view is while and after most of its rows are removed.
Window {
    id: win
    width: 100; height: 100; visible: true
    ListModel { id: rows; Component.onCompleted: { for (let i = 0; i < 30; i++) append({ n: i }) } }
    ListView {
        id: list
        anchors.fill: parent; model: rows; cacheBuffer: 0; reuseItems: false
        onContentYChanged: console.log("  at", contentY)
        delegate: Item {
            id: row
            required property int n
            width: 100; height: 25
            Component.onDestruction: console.log("  ends", n, y, list.contentY)
        }
    }
    property var steps: [
        ["far", () => { list.contentY = 400 }],
        ["fewer", () => { rows.remove(0, 25) }],
        ["clear", () => { rows.clear() }],
    ]
    property int n: 0
    Timer {
        interval: 50; running: true; repeat: true
        onTriggered: {
            if (win.n === win.steps.length) { Qt.quit(); return }
            const s = win.steps[win.n++]; console.log("--", s[0]); s[1](); list.forceLayout(); console.log("  returned", list.contentY, list.count)
        }
    }
}
