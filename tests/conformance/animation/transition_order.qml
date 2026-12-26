import QtQuick

Item {
    id: box
    states: State { name: "right"; PropertyChanges { target: box; x: 90; y: 6 } }
    transitions: Transition {
        onRunningChanged: {
            console.log("transition", running, box.x, box.y)
            if (!running) Qt.quit()
        }
        SequentialAnimation {
            ScriptAction { script: console.log("before", box.x, box.y) }
            NumberAnimation { property: "x"; duration: 32 }
            ScriptAction { script: console.log("after", box.x, box.y) }
        }
    }

    Component.onCompleted: {
        state = "right"
        console.log("returned", x, y)
    }
}
