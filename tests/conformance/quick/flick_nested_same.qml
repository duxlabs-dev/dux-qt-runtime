import QtQuick

Window {
    visible: true; width: 400; height: 1000
    property var input: ["press 50 100", "after 20", "move 50 80", "after 20", "move 50 60", "after 20", "move 50 40", "after 20", "move 50 20", "after 200", "release", "call report", "press 50 100", "after 20", "move 50 120", "after 20", "move 50 140", "after 20", "move 50 160", "after 20", "move 50 180", "after 20", "move 50 200", "after 200", "release", "call report", "press 150 100", "after 20", "move 150 120", "after 20", "move 150 140", "after 20", "move 150 160", "after 20", "move 150 180", "after 200", "release", "call report", "press 250 100", "after 20", "move 250 80", "after 20", "move 250 60", "after 20", "move 250 40", "after 20", "move 250 20", "after 200", "release", "call report", "press 350 100", "after 20", "move 350 80", "after 20", "move 350 60", "after 20", "move 350 40", "after 20", "move 350 20", "after 200", "release", "call report"]
    function report() { console.log(f.contentY, a.contentY, b.contentY, c.contentY, d.contentY); f.contentY = 200 }
    component Inner: Flickable {
        width: 100; height: 400; contentHeight: 1000; contentWidth: 100
        onDraggingChanged: console.log("inner", dragging)
        MouseArea { width: 100; height: 1000; onCanceled: console.log("canceled") }
    }
    Flickable {
        id: f; width: 400; height: 1000; contentWidth: 400; contentHeight: 3000; contentY: 200
        onDraggingChanged: console.log("outer", dragging)
        Inner { id: a } Inner { id: b; x: 100; boundsBehavior: Flickable.StopAtBounds }
        Inner { id: c; x: 200; interactive: false } Inner { id: d; x: 300; contentHeight: 400 }
    }
}
