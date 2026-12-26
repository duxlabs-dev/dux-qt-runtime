import QtQuick
import QtQuick.Controls.Basic

// What is behind an open popup: a modal one takes hovering, the wheel and presses, also from a pointer that rests.
Window {
    visible: true; width: 200; height: 200
    property var input: ["move 50 50", "wait 30", "call open", "wait 60", "move 52 52", "wait 30", "wheel 52 52 0 -120", "wait 30", "press 52 52", "wait 10", "release 52 52", "wait 30",
        "move 160 160", "wait 30", "wheel 160 160 0 -120", "wait 30", "move 52 52", "wait 30", "call close", "wait 60", "call next",
        "move 50 50", "wait 30", "call open", "wait 60", "move 52 52", "wait 30", "wheel 52 52 0 -120", "wait 30", "press 52 52", "wait 10", "release 52 52", "wait 30",
        "move 160 160", "wait 30", "wheel 160 160 0 -120", "wait 30", "move 52 52", "wait 30", "call close", "wait 60", "call next",
        "move 50 50", "wait 30", "call open", "wait 60", "move 52 52", "wait 30", "wheel 52 52 0 -120", "wait 30", "press 52 52", "wait 10", "release 52 52", "wait 30",
        "move 160 160", "wait 30", "wheel 160 160 0 -120", "wait 30", "move 52 52", "wait 30", "call close", "wait 60"]
    function open() { p.open() }
    function close() { p.close() }
    function next() { if (p.modal) { p.modal = false; p.dim = true } else p.dim = false; console.log("-- modal", p.modal, "dim", p.dim) }

    MouseArea {
        anchors.fill: parent; hoverEnabled: true
        onContainsMouseChanged: console.log("area", containsMouse)
        onWheel: console.log("area wheel")
        onPressed: console.log("area pressed")
    }
    Item {
        anchors.fill: parent
        HoverHandler { onHoveredChanged: console.log("handler", hovered) }
        WheelHandler { onWheel: console.log("handler wheel") }
    }
    Popup {
        id: p
        modal: true; width: 60; height: 60; x: 130; y: 130; closePolicy: Popup.NoAutoClose
        enter: null; exit: null
        onOpenedChanged: console.log("opened", opened)
        contentItem: Item { HoverHandler { onHoveredChanged: console.log("inside", hovered) } }
    }
}
