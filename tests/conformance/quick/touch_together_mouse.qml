import QtQuick
Window {
    visible: true; width: 400; height: 200
    property var input: ["touch press 0 20 20 press 1 180 20", "wait 30", "touch move 0 40 40 move 1 160 40", "wait 30", "touch move 0 50 60 move 1 150 60", "wait 30", "touch release 0 50 60 release 1 150 60", "wait 30",
      "touch press 0 220 20 press 1 280 20", "wait 30", "touch move 0 230 30 move 1 290 30", "wait 30", "touch move 0 250 40 move 1 310 40","wait 30","touch move 0 260 40 move 1 320 40","wait 30", "touch release 0 260 40 release 1 320 40","wait 30"]
    MouseArea { width: 100; height: 200; onPressed: m => console.log("A pressed", m.x, m.y); onPositionChanged: m => console.log("A moved", m.x, m.y); onReleased: console.log("A released"); onCanceled: console.log("A canceled") }
    MouseArea { x: 100; width: 100; height: 200; onPressed: m => console.log("B pressed", m.x, m.y); onPositionChanged: m => console.log("B moved", m.x, m.y); onReleased: console.log("B released"); onCanceled: console.log("B canceled")  }
    Item {
        x: 200; width: 200; height: 200
        DragHandler { minimumPointCount: 2; maximumPointCount: 2; target: null; onActiveChanged: console.log("active", active); onTranslationChanged: console.log("tr", activeTranslation); onCentroidChanged: console.log("centroid", centroid.position) }
    }
}
