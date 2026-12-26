import QtQuick

Item {
    id: root
    property bool done: false
    NumberAnimation on x {
        from: 3; to: 30; duration: 32
        onFinished: {
            console.log("finished", root.x)
            root.done = true
        }
    }
    onDoneChanged: console.log("done", done)
    Component.onDestruction: console.log("destroyed")
}
