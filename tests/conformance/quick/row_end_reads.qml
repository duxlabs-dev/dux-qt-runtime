import QtQuick

// What handlers of a row still find while it leaves: itself, its parts, its row of the model, the view and other rows.
Window {
    id: win
    width: 100; height: 100; visible: true
    property int shared: 1
    ListModel { id: rows; Component.onCompleted: { for (let i = 0; i < 30; i++) append({ n: i, word: "w" + i }) } }
    ListView {
        id: list
        anchors.fill: parent; model: rows; cacheBuffer: 0; reuseItems: false
        delegate: Item {
            id: row
            required property int index
            required property int n
            required property var model
            width: 100; height: 25
            property int twice: n * 2 + win.shared
            property alias kid: second.mark
            function told() { return "fn" + n }
            Item { id: first; property int mark: row.n + 100; x: 3; Component.onDestruction: console.log("  first", row.n, row.twice, second.mark, row.kid, mark, x, parent === row) }
            Rectangle {
                id: second
                property int mark: first.mark + 100
                anchors.fill: parent
                Component.onDestruction: console.log("  second", first.mark, mark, width, height, anchors.fill === row, row.children.length)
            }
            Loader { id: loader; sourceComponent: Item { property int m: row.n; Component.onDestruction: console.log("  loaded", m, row.n, first.mark, loader.item === this) } }
            Component.onDestruction: {
                console.log("  row", n, index, model.word, model.index, twice, told(), kid, loader.item !== null)
                console.log("  view", ListView.view === list, ListView.isCurrentItem, parent === list.contentItem, !!row.parent, list.count, list.contentY)
                const above = list.itemAtIndex(index - 1), below = list.itemAtIndex(index + 1), me = list.itemAtIndex(index)
                console.log("  near", above ? above.n : "-", below ? below.n : "-", me ? me === row : "-")
                console.log("  row of the model", index >= 0 && index < rows.count ? rows.get(index).word : "-", visible, y, width, height)
            }
        }
    }
    property var steps: [
        ["one", () => { list.contentY = 26 }],
        ["two more", () => { list.contentY = 80 }],
        ["far", () => { list.contentY = 400 }],
        ["back one", () => { list.contentY = 370 }],
        ["remove", () => { rows.remove(16) }],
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
