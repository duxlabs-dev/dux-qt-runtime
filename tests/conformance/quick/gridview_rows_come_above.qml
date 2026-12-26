import QtQuick

// Where a grid is after rows came, moved and went: a new first row takes the place of the old one.
Item {
    id: root
    width: 200; height: 200
    ListModel { id: m }
    component G: GridView { width: 100; height: 100; cellWidth: 40; cellHeight: 20; cacheBuffer: 0; model: m; delegate: Item { required property int index; required property int n; width: 40; height: 20 } }
    G { id: g }
    function dump(name) {
        g.forceLayout(); let a = []
        for (let i = 0; i < g.count; i++) { const o = g.itemAtIndex(i); if (o) a.push(o.index + ":" + o.n + "@" + o.x + "," + o.y) }
        console.log(name, "y", g.contentY, "o", g.originY, "h", g.contentHeight, a.join(" "))
    }
    function go(name, n, y, cur, f) {
        g.model = null; m.clear(); for (let i = 0; i < n; i++) m.append({ n: i }); g.model = m; g.currentIndex = cur; g.contentY = y; g.forceLayout()
        f(); dump(name)
    }
    function tick() {
        for (const [cn, n, y, cur] of [["few", 9, 0, -1], ["few cur", 9, 0, 0], ["top", 24, 0, -1], ["down", 24, 60, -1], ["down half", 24, 70, -1], ["down cur", 24, 60, 8]]) {
            if (!y) for (const [a, b, c] of [[3, 0, 1], [3, 0, 2], [3, 0, 3], [4, 0, 4], [4, 1, 2], [0, 3, 1], [0, 3, 2], [0, 4, 4], [1, 5, 3], [1, 8, 1]])
                if (a + c <= n && b + c <= n) go(cn + " move " + a + ">" + b + "x" + c, n, y, cur, () => m.move(a, b, c))
            for (const [a, c] of [[0, 1], [0, 2], [0, 3], [1, 2], [6, 1], [6, 2], [7, 3]]) {
                go(cn + " insert " + a + "x" + c, n, y, cur, () => m.insert(a, Array.from({ length: c }, (_, i) => ({ n: 100 + i }))))
                go(cn + " remove " + a + "x" + c, n, y, cur, () => m.remove(a, Math.min(c, n - a)))
            }
        }
        Qt.quit()
    }
    Timer { interval: 60; running: true; onTriggered: root.tick() }
}
