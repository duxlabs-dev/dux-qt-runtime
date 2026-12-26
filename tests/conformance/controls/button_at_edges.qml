import QtQuick
import QtQuick.Controls

// A button too ends before the points on its right and lower edge.
Window {
    visible: true
    width: 300; height: 200
    property var input: [].concat(...[[20, 100], [100, 20], [100, 100], [101, 20], [20, 178]].map(([x, y]) => ["move " + x + " " + y, "wait 30", "click " + x + " " + y, "call look"]))
    function look() { console.log("  now", a.hovered, b.hovered) }
    Button { id: a; width: 100; height: 100; hoverEnabled: true; onHoveredChanged: console.log("a", hovered); onClicked: console.log("a clicked") }
    AbstractButton { id: b; y: 110.4; width: 100; height: 67.6; hoverEnabled: true; onHoveredChanged: console.log("b", hovered); onClicked: console.log("b clicked") }
}
