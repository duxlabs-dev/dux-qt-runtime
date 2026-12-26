import QtQuick

// What clips an item has the points on its right and lower edge.
Window {
    visible: true
    width: 300; height: 200
    property var input: [].concat(...[[20, 100], [100, 20], [100, 100], [100.4, 20], [101, 20], [220, 100], [220, 99], [220, 101], [200, 100]].map(([x, y]) => ["move " + x + " " + y, "click " + x + " " + y]))

    component Heard: MouseArea { hoverEnabled: true; onEntered: console.log("in", objectName, mouseX, mouseY); onPressed: m => console.log("  press", objectName, m.x, m.y); onExited: console.log("  out", objectName) }
    Heard { objectName: "behind"; anchors.fill: parent }
    Item { width: 100; height: 100; clip: true; Heard { objectName: "clipped"; width: 150; height: 150 } }
    ListView {
        x: 200; width: 100; height: 100; clip: true; interactive: false; model: 5
        delegate: Heard { required property int index; objectName: "row " + index; width: 100; height: 30; HoverHandler { onHoveredChanged: console.log("  handler", parent.index, hovered) } TapHandler { onTapped: console.log("  tap", parent.index) } }
    }
}
