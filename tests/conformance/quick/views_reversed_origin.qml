import QtQuick

// Where the content of a view begins that lays its rows out from its end, with fewer rows than fit and with more.
Item {
    id: root
    width: 200; height: 200
    component L: ListView { property string n; width: 100; height: 60; delegate: Item { width: 40; height: 20 } verticalLayoutDirection: ListView.BottomToTop }
    component G: GridView { property string n; width: 100; height: 60; cellWidth: 40; cellHeight: 20; delegate: Item { width: 40; height: 20 } verticalLayoutDirection: ListView.BottomToTop }
    component P: Item { width: 10; height: 15 }
    component F: Item { width: 10; height: 7 }
    L { n: "l1"; model: 1 } L { n: "l2"; model: 2 } L { n: "l5"; model: 5 }
    L { n: "l1h"; model: 1; header: P {} } L { n: "l5h"; model: 5; header: P {} }
    L { n: "l1f"; model: 1; footer: F {} } L { n: "l5f"; model: 5; footer: F {} }
    L { n: "l1hf"; model: 1; header: P {} footer: F {} } L { n: "l5hf"; model: 5; header: P {} footer: F {} }
    L { n: "l1m"; model: 1; topMargin: 4 } L { n: "l5m"; model: 5; topMargin: 4 }
    L { n: "l1b"; model: 1; bottomMargin: 4 } L { n: "l5b"; model: 5; bottomMargin: 4 }
    L { n: "l1s"; model: 1; highlightRangeMode: ListView.StrictlyEnforceRange; preferredHighlightBegin: 10; preferredHighlightEnd: 30 } L { n: "l5s"; model: 5; highlightRangeMode: ListView.StrictlyEnforceRange; preferredHighlightBegin: 10; preferredHighlightEnd: 30 }
    G { n: "g1"; model: 1 } G { n: "g3"; model: 3 } G { n: "g9"; model: 9 }
    G { n: "g1h"; model: 1; header: P {} } G { n: "g9h"; model: 9; header: P {} }
    G { n: "g1f"; model: 1; footer: F {} } G { n: "g9f"; model: 9; footer: F {} }
    G { n: "g1hf"; model: 1; header: P {} footer: F {} } G { n: "g9hf"; model: 9; header: P {} footer: F {} }
    ListView { property string n: "x1"; width: 100; height: 60; orientation: ListView.Horizontal; layoutDirection: Qt.RightToLeft; model: 1; delegate: Item { width: 20; height: 10 } }
    ListView { property string n: "x9"; width: 100; height: 60; orientation: ListView.Horizontal; layoutDirection: Qt.RightToLeft; model: 9; delegate: Item { width: 20; height: 10 } }
    Component.onCompleted: { for (const v of root.children) if (v.n) { v.forceLayout(); console.log(v.n, "y", v.contentY, "o", v.originY, "h", v.contentHeight, "x", v.contentX, v.originX, v.contentWidth, v.atYBeginning, v.atYEnd, v.visibleArea.yPosition.toFixed(3), v.visibleArea.heightRatio.toFixed(3)) } Qt.quit() }
}
