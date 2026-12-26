import QtQuick

Window {
    visible: true; width: 200; height: 100
    property var input: ["press 10 10", "wait 120", "release", "press 10 10", "move 30 10", "wait 120", "release", "press 110 10", "wait 120", "release", "press 10 10", "move 12 10", "wait 120", "release"]
    MouseArea {
        width: 100; height: 100; pressAndHoldInterval: 60
        onPressAndHold: m => console.log("held", m.x, m.isClick, m.wasHeld, m.accepted)
        onReleased: m => console.log("released", m.wasHeld, m.isClick)
        onClicked: m => console.log("clicked", m.wasHeld)
    }
    MouseArea {
        x: 100; width: 100; height: 100; pressAndHoldInterval: 60
        onReleased: m => console.log("released", m.wasHeld)
        onClicked: m => console.log("clicked", m.wasHeld)
    }
}
