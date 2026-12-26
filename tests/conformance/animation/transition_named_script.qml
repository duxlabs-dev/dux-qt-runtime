import QtQuick

Item {
    id: box
    states: State {
        name: "go"
        StateChangeScript { name: "named"; script: console.log("named", box.x) }
        PropertyChanges { box.x: 50 }
        onCompleted: console.log("completed", box.x)
    }
    transitions: Transition {
        SequentialAnimation {
            ScriptAction { scriptName: "named" }
            NumberAnimation { property: "x"; duration: 30 }
            ScriptAction { script: console.log("last", box.x) }
        }
        onRunningChanged: { console.log("running", running, box.x); if (!running) Qt.quit() }
    }
    Component.onCompleted: state = "go"
}
