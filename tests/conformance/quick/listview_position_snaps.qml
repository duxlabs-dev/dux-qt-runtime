import QtQuick

// A view that snaps rests on the edge of a row wherever it was told to go.
Window {
    visible: true
    width: 400
    height: 200
    property var input: ["wait 30", "call look", "call contain", "wait 30", "call center", "wait 30", "call end", "wait 30", "call seen", "wait 30",
        "call last", "wait 30", "call near", "wait 30", "call look", "call content", "wait 30", "call look"]
    readonly property var all: [a, b, c, d]
    function look() { report("") }
    function report(when) { console.log(when, all.map(l => l.contentY.toFixed(1) + "/" + l.currentIndex).join(" ")) }
    function place(when, index, mode) { report(when + " before"); all.forEach(l => l.positionViewAtIndex(index, mode)); report(when) }
    function contain() { place("contain", 7, ListView.Contain) }
    function center() { place("center", 12, ListView.Center) }
    function end() { place("end", 15, ListView.End) }
    function seen() { place("visible", 3, ListView.Visible) }
    function last() { place("last", 29, ListView.End) }
    function near() { place("near", 28, ListView.Contain) }
    function content() { all.forEach(l => l.contentY -= 9); report("content") }
    component List: ListView { width: 90; height: 130; model: 30; delegate: Item { width: 90; height: 24 } }
    List { id: a; snapMode: ListView.SnapToItem }
    List { id: b; x: 100; snapMode: ListView.SnapOneItem }
    List { id: c; x: 200; snapMode: ListView.SnapOneItem; highlightRangeMode: ListView.ApplyRange; preferredHighlightBegin: 10; preferredHighlightEnd: 40 }
    GridView { id: d; x: 300; width: 90; height: 130; cellWidth: 45; cellHeight: 31; snapMode: GridView.SnapToRow; model: 30; delegate: Item { width: 45; height: 31 } }
}
