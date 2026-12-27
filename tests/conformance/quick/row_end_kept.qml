import QtQuick

// Rows whose handler keeps them or a part of them in a variable, and rows that destroy a part or themselves.
Window {
    id: win
    width: 100; height: 100; visible: true
    property var kept: null
    property var keptPart: null
    property var fn: null
    property int source: 1
    ListModel { id: rows; Component.onCompleted: { for (let i = 0; i < 40; i++) append({ n: i, what: ["row", "part", "closure", "part ends", "row ends", "makes", "nothing"][i % 7] }) } }
    Component { id: extra; Item { property int n; property int s: win.source; Component.onDestruction: console.log("  extra ends", n, s) } }
    ListView {
        id: list
        anchors.fill: parent; model: rows; cacheBuffer: 0; reuseItems: false
        delegate: Item {
            id: row
            required property int n
            required property string what
            property int s: win.source * 10
            onSChanged: console.log("  s", n, s)
            width: 100; height: 25
            Item { id: part; property int n: row.n; property int s: win.source; property int t: row.s; Component.onDestruction: console.log("  part ends", n) }
            Component.onDestruction: {
                console.log("  ends", n, what)
                switch (what) {
                case "row": win.kept = row; break
                case "part": win.keptPart = part; break
                case "closure": win.fn = () => row.n + part.n; break
                case "part ends": try { part.destroy() } catch (e) { console.log("  " + e.message) } break
                case "row ends": try { row.destroy() } catch (e) { console.log("  " + e.message) } break
                case "makes": win.kept = extra.createObject(row, { n }); console.log("  made", !!win.kept, win.kept ? win.kept.parent === row : "-"); break
                }
            }
        }
    }
    function look(when) {
        const safe = f => { try { return String(f()) } catch (e) { return e.name } }
        console.log("  " + when, "kept", !!kept, safe(() => kept.n), safe(() => kept.s), "part", !!keptPart, safe(() => keptPart.n), safe(() => keptPart.s),
            safe(() => keptPart.t), "closure", safe(() => fn()))
    }
    property var steps: [["row", 26], ["part", 51], ["closure", 76], ["part ends", 101], ["row ends", 126], ["makes", 151], ["three", 226], ["far", 600], ["back", 0]]
    property int n: 0
    Timer {
        interval: 60; running: true; repeat: true
        onTriggered: {
            if (win.n === win.steps.length) { Qt.quit(); return }
            win.look("before")
            const s = win.steps[win.n++]; console.log("--", s[0]); list.contentY = s[1]; list.forceLayout()
            win.look("returned")
            win.source++
            Qt.callLater(() => { win.source++; win.look("later") })
        }
    }
}
