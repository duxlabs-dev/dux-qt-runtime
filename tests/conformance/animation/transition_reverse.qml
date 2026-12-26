import QtQuick

Item {
    id: box
    states: State { name: "on"; PropertyChanges { target: box; x: 44 } }
    transitions: Transition {
        to: "on"; reversible: true
        NumberAnimation { properties: "x"; duration: 30 }
        onRunningChanged: {
            console.log("running", running, box.x)
            if (!running) {
                if (box.state === "on") Qt.callLater(() => box.state = "")
                else Qt.quit()
            }
        }
    }

    Component.onCompleted: {
        state = "on"
    }
}
