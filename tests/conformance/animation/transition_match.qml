import QtQuick

Item {
    id: box
    states: State { name: "on"; PropertyChanges { target: box; width: 10 } }
    transitions: [
        Transition { ScriptAction { script: console.log("wildcard") } },
        Transition { from: ""; to: "on"; ScriptAction { script: console.log("specific") } }
    ]

    Component.onCompleted: {
        state = "on"
        console.log(width)
        state = ""
        console.log(width)
        Qt.quit()
    }
}
