import QtQuick
Item {
    id: root
    width: 200; height: 200
    component L: ListView { property string n; width: 50; height: 20; model: 6; delegate: Item { width: 20; height: 30 } onContentYChanged: console.log(n, "y", contentY) }
    component G: GridView { property string n; cacheBuffer: 0; width: 50; height: 50; model: 6; cellWidth: 25; cellHeight: 25; delegate: Item { width: 20; height: 20 } }
    L { id: l1; n: "l1"; currentIndex: 2 }
    L { id: l2; n: "l2"; currentIndex: 2; topMargin: 4; bottomMargin: 5 }
    L { id: l3; n: "l3"; header: Item { height: 50; width: 5 } }
    L { id: l4; n: "l4"; currentIndex: 5; bottomMargin: 5; topMargin: 2; height: 40; footer: Item { height: 7; width: 5 } }
    G { id: g1; n: "g1"; leftMargin: 1 }
    G { id: g2; n: "g2"; width: 51; rightMargin: 1 }
    G { id: g3; n: "g3"; topMargin: 1; flow: GridView.FlowTopToBottom }
    G { id: g4; n: "g4"; layoutDirection: Qt.RightToLeft; width: 60; leftMargin: 3; rightMargin: 5 }
    G { id: g5; n: "g5"; layoutDirection: Qt.RightToLeft; width: 60 }
    G { id: g6; n: "g6"; verticalLayoutDirection: GridView.BottomToTop; height: 60; topMargin: 3; bottomMargin: 5 }
    G { id: g7; n: "g7"; width: 10; leftMargin: 3; rightMargin: 5 }
    property var ls: [l1, l2, l3, l4]
    property var gs: [g1, g2, g3, g4, g5, g6, g7]
    function tell(w) { ls.forEach(v => { v.forceLayout(); console.log(w, v.n, v.contentX, v.contentY, v.originY, v.currentIndex) }); gs.forEach(v => { v.forceLayout(); console.log(w, v.n, v.contentX, v.contentY, v.originX, v.originY, v.contentWidth, v.contentHeight, [0,1,2,3,4].map(i => { const c = v.itemAtIndex(i); return c ? c.x + "," + c.y : "-" }).join(" ")) }) }
    property var steps: [
      () => { ls.forEach(v => v.positionViewAtIndex(0, ListView.Beginning)) },
      () => { ls.forEach(v => v.positionViewAtIndex(5, ListView.End)); gs.forEach(v => { v.contentX = 8; v.contentY = 9; v.positionViewAtIndex(0, GridView.Contain) }) },
      () => { ls.forEach(v => v.positionViewAtBeginning()) },
      () => { ls.forEach(v => v.positionViewAtEnd()) },
      () => { ls.forEach(v => v.positionViewAtIndex(0, ListView.Contain)) },
      () => { ls.forEach(v => v.positionViewAtIndex(5, ListView.Contain)) },
      () => { ls.forEach(v => v.positionViewAtIndex(0, ListView.Visible)) },
      () => { ls.forEach(v => v.positionViewAtIndex(5, ListView.Visible)) },
      () => { ls.forEach(v => v.positionViewAtIndex(0, ListView.Center)) },
      () => { ls.forEach(v => { v.highlightMoveDuration = 0; v.currentIndex = 1 }) },
      () => { ls.forEach(v => { v.currentIndex = 5 }) },
      () => { ls.forEach(v => { v.currentIndex = 0 }) },
    ]
    property int at: 0
    Timer { interval: 40; running: true; repeat: true; onTriggered: { if (at == steps.length) { Qt.quit(); return } if (at == 0) tell("first"); steps[at](); tell(at + "a"); at++ } }
}
