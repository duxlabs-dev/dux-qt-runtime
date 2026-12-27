import QtQuick

// With another delegate, model or direction the rows end, with reuseItems too. What waits to be used again goes on doing so.
Item {
    id: root
    width: 200; height: 200
    ListModel { id: m; Component.onCompleted: { for (let i = 0; i < 9; i++) append({ n: i }) } }
    ListModel { id: m2; Component.onCompleted: { for (let i = 0; i < 2; i++) append({ n: 50 + i }) } }
    component D: Item { required property int index; required property int n; property string t; width: 40; height: 20
        ListView.onPooled: console.log(t, "pooled", n); ListView.onReused: console.log(t, "reused", index, n); Component.onCompleted: console.log(t, "made", n); Component.onDestruction: if (root.s < root.steps.length) console.log(t, "unmade", n) }
    Component { id: a; D { t: "a" } }
    Component { id: b; D { t: "b" } }
    ListView { id: v; width: 100; height: 40; cacheBuffer: 0; reuseItems: true; model: m; delegate: a }
    property var steps: [
        ["scroll", () => { v.contentY = 30 }],
        ["back", () => { v.contentY = 0 }],
        ["no pool", () => { v.reuseItems = false; v.reuseItems = true }],
        ["delegate", () => { v.delegate = b }],
        ["scroll", () => { v.contentY = 60 }],
        ["no pool", () => { v.reuseItems = false; v.reuseItems = true }],
        ["model", () => { v.model = m2 }],
        ["back", () => { v.model = m }],
        ["orientation", () => { v.orientation = ListView.Horizontal }],
        ["orientation", () => { v.orientation = ListView.Vertical }],
        ["direction", () => { v.verticalLayoutDirection = ListView.BottomToTop }],
        ["scroll", () => { v.contentY = -100 }],
        ["at", () => { v.positionViewAtIndex(0, ListView.Beginning) }],
        ["off", () => { v.reuseItems = false }],
        ["scroll", () => { v.contentY = -100 }],
        ["on", () => { v.reuseItems = true }],
        ["clear", () => { m.clear() }],
        ["null", () => { v.model = null }],
    ]
    property int s: 0
    Timer { interval: 40; running: true; repeat: true; onTriggered: { if (s === steps.length) return Qt.quit(); const [k, f] = steps[s++]; console.log("--", k); f(); v.forceLayout() } }
}
