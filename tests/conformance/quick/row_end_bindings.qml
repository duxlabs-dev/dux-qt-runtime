import QtQuick

// Which bindings and handlers of a row still run while it leaves, right after, and in the next turn.
Window {
    id: win
    width: 100; height: 100; visible: true
    property int shared: 1
    property int ended: 0
    signal tick(string when)
    property var kept: []
    ListModel { id: rows; Component.onCompleted: { for (let i = 0; i < 30; i++) append({ n: i, word: "w" + i }) } }
    ListView {
        id: list
        anchors.fill: parent; model: rows; cacheBuffer: 0; reuseItems: false
        delegate: Item {
            id: row
            required property int index
            required property int n
            required property string word
            width: 100; height: 25
            readonly property bool told: n % 4 === 0
            property int fromWin: { if (told && win.ended) console.log("  run fromWin", n, win.shared); return win.shared }
            property int fromRow: { if (told && win.ended) console.log("  run fromRow", n, fromWin); return fromWin * 2 }
            onFromWinChanged: if (told) console.log("  changed fromWin", n, fromWin)
            onFromRowChanged: if (told) console.log("  changed fromRow", n, fromRow)
            onWordChanged: if (told) console.log("  changed word", n, word)
            onIndexChanged: if (told) console.log("  changed index", n, index)
            Item {
                id: part
                property int deep: { if (row.told && win.ended) console.log("  run deep", row.n, row.fromRow); return row.fromRow + sibling.width }
                onDeepChanged: if (row.told) console.log("  changed deep", row.n, deep)
            }
            Item { id: sibling; width: 1 }
            Binding { target: sibling; property: "height"; value: win.shared * 3; onValueChanged: if (row.told) console.log("  value", row.n, value) }
            Connections { target: win; function onTick(when) { if (row.told) console.log("  hears", when, row.n) } }
            Component.onDestruction: {
                if (!told) return
                console.log("  start", n, fromWin, fromRow, part.deep, sibling.height)
                win.ended++
                win.shared++
                console.log("  after shared", n, fromWin, fromRow, part.deep, sibling.height)
                fromWin = 50
                console.log("  after write", n, fromWin, fromRow, part.deep)
                win.tick("while")
                if (index >= 0) rows.setProperty(index, "word", "changed" + n)
                console.log("  end", n, word)
            }
            Component.onCompleted: if (told) win.kept.push(row)
        }
    }
    property var steps: [
        ["one row", () => { list.contentY = 26 }],
        ["more", () => { list.contentY = 130 }],
        ["far", () => { list.contentY = 400 }],
        ["remove", () => { rows.remove(16) }],
        ["clear", () => { rows.clear() }],
    ]
    property int n: 0
    Timer {
        interval: 60; running: true; repeat: true
        onTriggered: {
            if (win.n === win.steps.length) { Qt.quit(); return }
            const s = win.steps[win.n++]; console.log("--", s[0]); s[1](); list.forceLayout(); console.log("  returned")
            win.shared += 10; win.tick("after")
            Qt.callLater(() => { win.shared += 100; win.tick("later") })
        }
    }
}
