import QtQuick

Window {
    visible: true; width: 200; height: 100
    property var input: ["move 30 30", "wait 30", "cursor", "move 80 80", "wait 30", "cursor", "move 150 30", "wait 30", "cursor"]
    component H: HoverHandler { onHoveredChanged: console.log(objectName, hovered) }
    Item { width: 200; height: 100; H { objectName: "under"; cursorShape: Qt.IBeamCursor }
        Item { width: 50; height: 50; H { objectName: "blocks"; blocking: true; cursorShape: Qt.CrossCursor } }
        Item { x: 60; y: 60; width: 50; height: 50; H { objectName: "passes" } }
        MouseArea { x: 140; width: 50; height: 50; hoverEnabled: true; cursorShape: Qt.PointingHandCursor } }
}
