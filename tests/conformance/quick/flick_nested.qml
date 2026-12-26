import QtQuick

Window {
    visible: true; width: 200; height: 200
    property var input: ["press 90 90", "after 100", "move 60 90", "after 100", "move 40 90", "after 100", "move 25 90", "after 300", "release", "call report", "press 90 90", "after 100", "move 90 60", "after 100", "move 90 40", "after 100", "move 90 25", "after 300", "release", "call report"]
    function report() { console.log(v.contentX, v.contentY, h.contentX, h.contentY) }
    Flickable {
        id: v; width: 200; height: 200; contentWidth: 200; contentHeight: 1000
        onDraggingChanged: console.log("v dragging", dragging)
        Flickable { id: h; width: 200; height: 200; contentWidth: 1000; contentHeight: 200; onDraggingChanged: console.log("h dragging", dragging) }
    }
}
