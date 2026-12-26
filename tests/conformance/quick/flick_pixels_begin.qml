import QtQuick

// On macOS the event that begins a scroll moves already. It is one of the two that only start it.
Window {
    width: 200; height: 200; visible: true
    Flickable {
        anchors.fill: parent; contentHeight: 5000; contentY: 1000
        onContentYChanged: console.log("y", contentY)
        onMovementStarted: console.log("started", contentY)
        onMovementEnded: console.log("ended", contentY)
        onDraggingChanged: console.log("dragging", dragging)
    }
    property list<string> input: [
        "wheel 50 50 0 -6 0 -3 begin", "wheel 50 50 0 -16 0 -8 update", "wheel 50 50 0 -28 0 -14 update",
        "wheel 50 50 0 -40 0 -20 update", "wheel 50 50 0 0 end",
        "wheel 50 50 0 0 0 0 begin", "wheel 50 50 0 10 0 5 update", "wheel 50 50 0 18 0 9 update",
        "wheel 50 50 0 24 0 12 update", "wheel 50 50 0 0 end"
    ]
}
