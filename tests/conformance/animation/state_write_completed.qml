import QtQuick

Item {
    id: root

    property int v: 0
    property int w: 0

    onStateChanged: console.log("state", state, v, w)

    states: [
        State {
            name: "a"
            PropertyChanges { root.v: 1 }
            onCompleted: {
                console.log("completed a", root.v)
                root.state = "b"
                console.log("written", root.state, root.v, root.w)
            }
        },
        State {
            name: "b"
            PropertyChanges { root.w: 1 }
            onCompleted: console.log("completed b", root.v, root.w)
        }
    ]

    Component.onCompleted: {
        state = "a"
        console.log("end", state, v, w)
        Qt.quit()
    }
}
