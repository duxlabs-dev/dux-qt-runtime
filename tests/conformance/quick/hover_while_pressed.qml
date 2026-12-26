import QtQuick

// With a button held, what is hovered follows the pointer at a frame that draws something new, unless an item has the grab.
Window {
    visible: true
    width: 400; height: 300
    property bool lively: false
    property var input: [].concat(...[false, true].map(l => [].concat(...[20, 70, 120, 170].map(y => ["move 50 " + y, "wait 50", "press 50 " + y, "wait 50", "move 150 " + y, "wait 80", "move 250 " + y, "wait 80", "call says", "release 250 " + y, "wait 50", "call says", "move 251 " + y, "wait 50", "call says"]), l ? [] : ["call enliven"])))
    function says() { console.log("  now", areas.itemAt(0).containsMouse, areas.itemAt(1).containsMouse, handlers.itemAt(0).on, handlers.itemAt(1).on) }
    function enliven() { console.log("lively"); lively = true }

    Rectangle { x: 380; width: 10; height: 10; color: "red"; RotationAnimation on rotation { running: lively; loops: Animation.Infinite; from: 0; to: 360; duration: 700 } }
    Repeater { id: areas; model: 2; MouseArea { required property int index; x: 100 * index; width: 100; height: 200; hoverEnabled: true; acceptedButtons: Qt.NoButton; onContainsMouseChanged: console.log("area", index, containsMouse) } }
    Repeater { id: handlers; model: 2; Item { required property int index; property alias on: h.hovered; x: 200 * index; width: 200; height: 200; HoverHandler { id: h; onHoveredChanged: console.log("handler", parent.index, hovered) } } }
    Item { width: 300; height: 40; DragHandler { target: null; onActiveChanged: console.log("drag", active) } }
    Item { y: 50; width: 300; height: 40; TapHandler { onPressedChanged: console.log("tap", pressed) } }
    Item { y: 100; width: 300; height: 40; MouseArea { anchors.fill: parent; onPressedChanged: console.log("area pressed", pressed) } }
}
