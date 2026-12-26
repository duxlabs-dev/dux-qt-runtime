import QtQuick

Item {
    id: box
    Behavior on x { NumberAnimation { duration: 100; onRunningChanged: console.log("behavior", running) } }
    states: State { name: "go"; PropertyChanges { target: box; x: 33 } }
    transitions: Transition {
        NumberAnimation { property: "x"; duration: 30 }
        onRunningChanged: { console.log("transition", running, box.x); if (!running) Qt.quit() }
    }

    Component.onCompleted: {
        state = "go"
    }
}
