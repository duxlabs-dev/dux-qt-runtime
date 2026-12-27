import QtQuick

Window {
    id: win
    visible: true
    width: 200
    height: 100
    property bool busy: false
    property var input: [
        "move 160 60", "move 60 40", "wait 100", "call state",
        "click 60 40", "wait 100", "call state", "call finish", "wait 100", "call state",
        "move 61 40", "call state", "move 160 60", "call state", "move 60 40", "call state"
    ]
    function finish() { busy = false }
    function state() { console.log(busy, action.containsMouse, action.mouseX) }

    Rectangle {
        x: 40; y: 20; width: 40; height: 40
        color: win.busy ? "gray" : action.containsMouse ? "red" : "blue"
        MouseArea {
            id: action
            anchors.fill: parent
            hoverEnabled: true
            enabled: !win.busy
            onClicked: win.busy = true
            onEntered: console.log("enter")
            onExited: console.log("exit")
        }
    }
}
