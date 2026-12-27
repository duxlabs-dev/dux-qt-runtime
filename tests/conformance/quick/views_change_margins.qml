import QtQuick
Item {
    id: root
    width: 200; height: 200
    component F: Flickable { property string n; width: 50; height: 50; contentHeight: 100; contentWidth: 100; onContentYChanged: console.log(n, "y", contentY); onContentXChanged: console.log(n, "x", contentX) }
    component L: ListView { property string n; width: 50; height: 50; model: 6; delegate: Item { width: 20; height: 20 } onContentYChanged: console.log(n, "y", contentY); onContentXChanged: console.log(n, "x", contentX); }
    component G: GridView { property string n; width: 50; height: 50; model: 16; cellWidth: 25; cellHeight: 25; delegate: Item { width: 20; height: 20 } onContentYChanged: console.log(n, "y", contentY); onContentXChanged: console.log(n, "x", contentX);  }
    F { id: f1; n: "f1" }
    F { id: f2; n: "f2"; contentHeight: 30 }
    F { id: f3; n: "f3"; topMargin: 4; leftMargin: 4 }
    F { id: f4; n: "f4"; contentHeight: -1; topMargin: 4; leftMargin: 4 }
    L { id: l1; n: "l1" }
    L { id: l2; n: "l2"; model: 2 }
    L { id: l3; n: "l3"; topMargin: 4; leftMargin: 4 }
    L { id: l4; n: "l4"; header: Item { width: 10; height: 10 } }
    L { id: l5; n: "l5"; verticalLayoutDirection: ListView.BottomToTop }
    L { id: l6; n: "l6"; verticalLayoutDirection: ListView.BottomToTop; bottomMargin: 4 }
    G { id: g1; n: "g1" }
    property var all: [f1, f2, f3, f4, l1, l2, l3, l4, l5, l6, g1]
    function tell(w) { all.forEach(v => { v.forceLayout?.(); console.log(w, v.n, v.contentX, v.contentY, v.atYBeginning, v.atYEnd) }) }
    property var steps: [
      () => { all.forEach(v => v.topMargin = 7) },
      () => { all.forEach(v => v.bottomMargin = 6) },
      () => { all.forEach(v => v.leftMargin = 5) },
      () => { all.forEach(v => v.contentY = 20) },
      () => { all.forEach(v => v.topMargin = 9) },
      () => { all.forEach(v => v.returnToBounds()) },
      () => { all.forEach(v => v.contentY = -9) },
      () => { all.forEach(v => v.topMargin = 3) },
      () => { all.forEach(v => v.topMargin = 0) },
      () => { all.forEach(v => { v.leftMargin = 0; v.bottomMargin = 0 }) },
    ]
    property int at: 0
    Timer { interval: 40; running: true; repeat: true; onTriggered: { if (at == steps.length) { Qt.quit(); return } if (at == 0) tell("first"); steps[at](); tell(at + "a"); at++ } }
}
