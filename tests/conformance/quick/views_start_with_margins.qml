import QtQuick
Item {
    id: root
    width: 200; height: 200
    component F: Flickable { property string n; width: 50; height: 50; contentHeight: 100; contentWidth: 100; onContentYChanged: console.log(n, "y", contentY); onContentXChanged: console.log(n, "x", contentX); Component.onCompleted: console.log(n, "done", contentX, contentY, originY) }
    component L: ListView { property string n; width: 50; height: 50; delegate: Item { width: 20; height: 20 } onContentYChanged: console.log(n, "y", contentY); onContentXChanged: console.log(n, "x", contentX); onCountChanged: console.log(n, "count", count); Component.onCompleted: console.log(n, "done", contentX, contentY, originY) }
    component G: GridView { property string n; width: 50; height: 50; cellWidth: 25; cellHeight: 25; delegate: Item { width: 20; height: 20 } onContentYChanged: console.log(n, "y", contentY); onContentXChanged: console.log(n, "x", contentX); onCountChanged: console.log(n, "count", count); Component.onCompleted: console.log(n, "done", contentX, contentY, originY) }
    F { n: "f1"; topMargin: 5; contentY: 20 }
    F { n: "f2"; topMargin: 5; leftMargin: 7; contentY: 0 }
    F { n: "f3"; bottomMargin: 5; rightMargin: 7 }
    L { n: "l1"; topMargin: 5; model: 6; contentY: 20 }
    L { n: "l2"; topMargin: 5; model: 6; contentY: 0 }
    L { n: "l3"; topMargin: 5; leftMargin: 7; model: 6 }
    L { n: "l4"; topMargin: 5; leftMargin: 7; model: 6; orientation: ListView.Horizontal }
    L { n: "l5"; bottomMargin: 5; topMargin: 3; model: 6; verticalLayoutDirection: ListView.BottomToTop }
    L { n: "l6"; bottomMargin: 5; topMargin: 3; model: 6; verticalLayoutDirection: ListView.BottomToTop; header: Item { width: 10; height: 10 } }
    L { n: "l7"; topMargin: 3; model: 6; currentIndex: 3 }
    L { n: "l8"; topMargin: 3; model: 6; currentIndex: 5 }
    L { n: "l9"; topMargin: 3; model: 1; header: Item { width: 10; height: 10 } }
    L { n: "la"; topMargin: 3; model: 6; highlightRangeMode: ListView.StrictlyEnforceRange; preferredHighlightBegin: 10; preferredHighlightEnd: 30 }
    L { n: "lc"; topMargin: 3; model: 6; highlightRangeMode: ListView.ApplyRange; preferredHighlightBegin: 10; preferredHighlightEnd: 30 }
    L { n: "ld"; topMargin: 3; model: 6; height: 0 }
    L { n: "le"; topMargin: 3; model: 6; snapMode: ListView.SnapToItem }
    L { n: "lf"; topMargin: 3; leftMargin: 7; layoutDirection: Qt.RightToLeft; rightMargin: 9; model: 6; orientation: ListView.Horizontal }
    G { n: "g1"; topMargin: 5; model: 6; contentY: 20 }
    G { n: "g4"; topMargin: 5; leftMargin: 7; model: 16; flow: GridView.FlowTopToBottom }
    G { n: "g5"; bottomMargin: 5; topMargin: 3; model: 16; verticalLayoutDirection: ListView.BottomToTop }
    G { n: "g7"; topMargin: 3; model: 26; currentIndex: 13 }
    G { n: "g9"; topMargin: 3; model: 1; header: Item { width: 10; height: 10 } }
    L { id: x; n: "x"; topMargin: 3; model: 0; header: Item { width: 10; height: 10 } }
    Timer { interval: 50; running: true; onTriggered: { console.log("change"); x.header = null; x.model = 3 } }
    Timer { interval: 100; running: true; onTriggered: { Qt.quit() } }
}
