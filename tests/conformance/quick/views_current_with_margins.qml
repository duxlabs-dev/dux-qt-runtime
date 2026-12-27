import QtQuick
Item {
    id: root
    width: 200; height: 200
    component L: ListView { property string n; width: 50; height: 10; topMargin: 3; highlightMoveDuration: 0; highlightResizeDuration: 0; model: 6; delegate: Item { width: 20; height: 20 } onContentYChanged: console.log(n, "y", contentY); onContentXChanged: console.log(n, "x", contentX); }
    component G: GridView { property string n; width: 50; height: 50; topMargin: 3; highlightMoveDuration: 0; model: 16; cellWidth: 25; cellHeight: 50; delegate: Item { width: 20; height: 20 } onContentYChanged: console.log(n, "y", contentY); onContentXChanged: console.log(n, "x", contentX);  }
    L { id: l1; n: "l1" }
    L { id: l2; n: "l2"; currentIndex: 0 }
    L { id: l3; n: "l3"; currentIndex: 0; height: 20 }
    L { id: l4; n: "l4"; currentIndex: 1; height: 20 }
    L { id: l5; n: "l5"; height: 20; header: Item { width: 5; height: 5 } }
    L { id: l6; n: "l6"; currentIndex: 0; height: 20; header: Item { width: 5; height: 5 } }
    L { id: l7; n: "l7"; height: 30; highlightRangeMode: ListView.ApplyRange; preferredHighlightBegin: 10; preferredHighlightEnd: 30 }
    L { id: l8; n: "l8"; topMargin: 0; height: 30; highlightRangeMode: ListView.ApplyRange; preferredHighlightBegin: 0; preferredHighlightEnd: 10 }
    L { id: l9; n: "l9"; currentIndex: 0; topMargin: 0; height: 30; highlightRangeMode: ListView.ApplyRange; preferredHighlightBegin: 0; preferredHighlightEnd: 10 }
    L { id: la; n: "la"; model: 0 }
    L { id: lb; n: "lb"; model: 0; height: 20 }
    L { id: lc; n: "lc"; currentIndex: -1; height: 20 }
    L { id: ld; n: "ld"; topMargin: 0; height: 30; header: Item { width: 5; height: 5 } }
    G { id: g1; n: "g1" }
    G { id: g2; n: "g2"; currentIndex: 0 }
    G { id: g5; n: "g5"; leftMargin: 3; rightMargin: 5; topMargin: 2; bottomMargin: 6; layoutDirection: Qt.RightToLeft; flow: GridView.FlowTopToBottom }
    G { id: g6; n: "g6"; leftMargin: 3; rightMargin: 5; topMargin: 2; bottomMargin: 6; verticalLayoutDirection: GridView.BottomToTop; flow: GridView.FlowTopToBottom }
    property var all: [l1, l2, l3, l4, l5, l6, l7, l8, l9, la, lb, lc, ld, g1, g2, g5, g6]
    function tell(w) { all.forEach(v => { v.forceLayout?.(); console.log(w, v.n, v.contentX, v.contentY, v.originY, v.currentIndex) }) }
    property var steps: [
      () => { all.forEach(v => v.currentIndex = 1) },
      () => { all.forEach(v => v.currentIndex = 0) },
      () => { all.forEach(v => v.model = 5) },
      () => { all.forEach(v => { v.contentY = 30; v.positionViewAtBeginning() }) },
      () => { all.forEach(v => { v.contentY = 30; v.positionViewAtIndex(0, ListView.Beginning) }) },
      () => { all.forEach(v => { v.contentY = 30; v.positionViewAtIndex(0, ListView.Visible) }) },
      () => { all.forEach(v => { v.contentY = 30; v.positionViewAtIndex(0, ListView.Contain) }) },
      () => { all.forEach(v => { v.model = [1, 2, 3] }) },
      () => { all.forEach(v => { v.contentY = 30; v.model = [1, 2, 3, 4] }) },
      () => { all.forEach(v => { v.model = 0 }) },
      () => { all.forEach(v => { v.model = 4 }) },
    ]
    property int at: 0
    Timer { interval: 40; running: true; repeat: true; onTriggered: { if (at == steps.length) { Qt.quit(); return } if (at == 0) tell("first"); steps[at](); tell(at + "a"); at++ } }
}
