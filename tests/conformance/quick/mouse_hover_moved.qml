import QtQuick

Window {
    id: win
    visible: true; width: 200; height: 100
    property var input: ["move 10 10", "wait 200", "call shift", "wait 200", "call back", "wait 200", "call off", "wait 200", "call on", "wait 200"]
    function shift() { console.log("shift"); a.x = 100 }
    function back() { console.log("back"); a.x = 0 }
    function off() { console.log("off"); a.visible = false }
    function on() { console.log("on"); a.visible = true }
    MouseArea {
        id: a
        width: 50; height: 50; hoverEnabled: true
        onContainsMouseChanged: console.log("containsMouse", containsMouse)
    }
}
