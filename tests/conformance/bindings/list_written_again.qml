import QtQuick
Item {
    id: root
    property list<var> a
    property list<int> b
    property list<string> c
    property list<real> d
    property list<point> e
    property list<date> f
    property list<bool> g
    property list<url> h
    property list<QtObject> q
    property list<color> k
    onAChanged: console.log("a", JSON.stringify(a))
    onBChanged: console.log("b", b)
    onCChanged: console.log("c", c)
    onDChanged: console.log("d", d)
    onEChanged: console.log("e", e.length)
    onFChanged: console.log("f", f.length)
    onGChanged: console.log("g", g)
    onHChanged: console.log("h", h)
    onQChanged: console.log("q", q.length)
    onKChanged: console.log("k", k)
    Component.onCompleted: {
        const sets = { a: [1, "x", null], b: [1, 2], c: ["x"], d: [1.5], e: [Qt.point(1, 2)], f: [new Date(4)], g: [true], h: ["a:b"], q: [root], k: ["red"] }
        for (const n in sets) {
            console.log("---", n)
            console.log("set"); root[n] = sets[n]
            console.log("again"); root[n] = sets[n]
            console.log("equal"); root[n] = [...sets[n]]
            console.log("itself"); root[n] = root[n]
            console.log("slice"); root[n] = root[n].slice()
            console.log("empty"); root[n] = []
            console.log("empty again"); root[n] = []
        }
        console.log("turn"); turn = 1; console.log("turn"); turn = 7; Qt.quit()
    }
    property int turn: 0
    property list<int> bound: [turn > 5 ? 1 : 0, 2]
    onBoundChanged: console.log("bound", bound)
    property list<var> boundv: [turn > 5 ? 1 : 0, 2]
    onBoundvChanged: console.log("boundv", boundv)
    Timer { interval: 1; running: true; onTriggered: { console.log("turn"); turn = 1; console.log("turn"); turn = 7 } }
}
