import QtQuick

Window {
    visible: true; width: 300; height: 200
    property var input: ["press 50 50", "wait 20", "call mark", "wait 150", "release", "press 50 50", "release", "press 50 50", "after 20", "move 50 20", "after 20", "move 50 10", "after 300", "release"]
    function mark() { console.log("waited") }
    Flickable {
        width: 100; height: 100; contentWidth: 100; contentHeight: 1000; pressDelay: 100
        onDraggingChanged: console.log("dragging", dragging)
        MouseArea { anchors.fill: parent; onPressed: m => console.log("pressed", m.y); onReleased: console.log("released"); onClicked: console.log("clicked"); onCanceled: console.log("canceled") }
    }
}
