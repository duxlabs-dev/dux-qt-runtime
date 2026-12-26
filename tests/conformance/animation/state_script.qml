import QtQuick

Item {
    id: box
    states: State {
        name: "on"
        PropertyChanges { target: box; x: 12 }
        StateChangeScript { script: console.log("script", box.state, box.x) }
    }
    onStateChanged: console.log("state", state, x)
    onXChanged: console.log("x", state, x)

    Component.onCompleted: {
        state = "on"
        console.log("end", x)
        Qt.quit()
    }
}
