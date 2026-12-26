import QtQuick

Item {
    id: root

    property int v: 0
    property int w: 0

    onStateChanged: console.log("state", state)

    states: [
        State {
            name: "a"
            PropertyChanges { root.v: 1 }
            onCompleted: {
                console.log("completed a")
                root.state = "b"
                console.log("written", root.state)
            }
        },
        State {
            name: "b"
            PropertyChanges { root.w: 1 }
            onCompleted: console.log("completed b")
        }
    ]
    transitions: Transition {
        PropertyAction { properties: "v,w" }
    }

    Component.onCompleted: {
        state = "a"
        console.log("end", state, v, w)
        Qt.quit()
    }
}
