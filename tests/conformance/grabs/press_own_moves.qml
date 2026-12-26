import QtQuick
import "scripts"

Window {
    visible: true
    width: 200
    height: 200
    property var input: ["press 20 20", "move 20 40", "move 20 60", "move 300 60", "move 310 60", "move 30 60", "move 40 60", "release", "wait 30", "move 50 50", "wait 30"]
    LoggedArea {
        objectName: "own"
        onPositionChanged: m => console.log("pos", m.x, m.y, m.buttons, pressed, containsMouse)
        onEntered: console.log("entered")
        onExited: console.log("exited")
        LoggedDrag {
            objectName: "drag"
        }
    }
}
