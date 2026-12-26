import QtQuick

Window {
    visible: true; width: 200; height: 100
    property var input: ["move 10 10", "call off", "wait 40", "move 12 12", "call on", "wait 40", "move 14 14"]
    function off() { console.log("off"); a.enabled = false }
    function on() { console.log("on"); a.enabled = true }
    MouseArea {
        id: a; width: 100; height: 100; hoverEnabled: true
        onContainsMouseChanged: console.log("containsMouse", containsMouse)
    }
}
