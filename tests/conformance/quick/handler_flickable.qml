import QtQuick
Window { visible: true; width: 300; height: 200
 property var input: ["press 10 10", "move 10 30", "release", "press 60 100", "move 60 70", "move 60 50", "release", "press 110 10", "move 110 40", "move 110 60", "release"]

 Item { width: 50; height: 200; TapHandler { gesturePolicy: TapHandler.WithinBounds; onActiveChanged: console.log("active", active); onGrabChanged: (t, p) => console.log("grab", t, p.position) } }
 Flickable { x: 50; width: 50; height: 200; contentHeight: 1000; onDraggingChanged: console.log("dragging", dragging)
   Item { width: 50; height: 1000; TapHandler { gesturePolicy: TapHandler.WithinBounds; onCanceled: console.log("canceled"); onPressedChanged: console.log("pressed", pressed); onGrabChanged: (t, p) => console.log("grab", t) } } }
 Flickable { x: 100; width: 50; height: 200; contentHeight: 1000; contentY: 100; onDraggingChanged: console.log("dragging", dragging)
   Item { width: 50; height: 1000; DragHandler { target: null; onActiveChanged: console.log("drag", active); onGrabChanged: (t, p) => console.log("grab", t) } } } }
