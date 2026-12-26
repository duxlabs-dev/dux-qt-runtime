import QtQuick

Window {
    visible: true; width: 200; height: 100
    property var input: ["move 30 30", "move 70 70", "move 150 10", "move 30 30", "press 30 30", "move 35 35", "release", "call off", "move 36 36", "call on", "move 37 37"]
    function off() { inner.enabled = false; console.log("off") }
    function on() { inner.enabled = true; console.log("on") }
    component H: HoverHandler { onHoveredChanged: if (hovered || objectName === "sibling") console.log(objectName, hovered, active, point.position) }
    HoverHandler { onHoveredChanged: if (hovered) console.log("window") }
    Item { x: 20; y: 20; width: 100; height: 80
        H { objectName: "outer" }
        MouseArea { width: 50; height: 50; hoverEnabled: true; onContainsMouseChanged: console.log("area", containsMouse)
            H { id: inner; objectName: "inner"; cursorShape: Qt.PointingHandCursor } }
        Item { width: 100; height: 100; H { objectName: "sibling" } } }
}
