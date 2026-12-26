import QtQuick

// Drags over several rows with SnapOneItem that rest before the release.
Window {
    visible: true
    width: 240; height: 80
    function drag(by) {
        const x = by > 0 ? 20 : 220, out = ["call home", "press " + x + " 30"]
        for (let i = 1; i <= 10; ++i) out.push("move " + (x + by * i / 10) + " 30", "wait 10")
        out.push("after 150")
        return out.concat("release " + (x + by) + " 30", "wait 700", "call show")
    }
    property var input: [].concat(...[100, 110, 200].map(d => drag(-d)), ...[140].map(d => drag(d)))
    function home() { list.contentX = 0; if (at++ > 2) list.contentX = 138 }
    property int at: 0
    function show() { console.log(at, list.contentX.toFixed(1), list.currentIndex) }
    ListView {
        id: list
        width: 236; height: 64
        orientation: ListView.Horizontal; spacing: 8; boundsBehavior: Flickable.StopAtBounds; snapMode: ListView.SnapOneItem
        model: 9
        delegate: Rectangle { width: 61; height: 64; color: index % 2 ? "red" : "blue" }
    }
}
