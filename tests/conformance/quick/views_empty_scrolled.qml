import QtQuick

// A view without rows keeps an offset that code gave it, unless its spacing or the size of its cells changed since it last had some.
Item {
    id: root
    width: 200; height: 200
    component L: ListView { property string n; property ListModel m: ListModel {} width: 100; height: 60; model: m; delegate: Item { width: 10; height: 20 } }
    component G: GridView { property string n; property ListModel m: ListModel {} width: 100; height: 60; model: m; delegate: Item { width: 10; height: 20 } }
    L { id: plain; n: "plain" }
    L { id: head; n: "head"; header: Item { width: 10; height: 15 } }
    L { id: none; n: "null"; model: null }
    L { id: spaced; n: "spaced"; spacing: 3 }
    G { id: gplain; n: "gplain" }
    G { id: ghead; n: "ghead"; header: Item { width: 10; height: 15 } }
    G { id: gcell; n: "gcell"; cellWidth: 40 }
    property var steps: [
        ["start", v => {}],
        ["spacing", v => { if (v.spacing !== undefined) v.spacing = 5 }],
        ["cells", v => { if (v.cellHeight !== undefined) v.cellHeight = 33 }],
        ["rows", v => { v.m.append({ a: 1 }); v.m.append({ a: 2 }) }],
        ["cleared", v => { v.m.clear() }],
        ["scrolled", v => {}],
    ]
    property int s: 0
    Timer {
        interval: 30; running: true; repeat: true
        onTriggered: {
            if (root.s === root.steps.length) return Qt.quit()
            const [name, f] = root.steps[root.s++]
            console.log("--", name)
            for (const v of [plain, head, none, spaced, gplain, ghead, gcell]) {
                f(v); v.forceLayout(); const before = v.contentY
                v.contentY = 25; v.forceLayout()
                console.log("  ", v.n, before, v.contentY)
            }
        }
    }
}
