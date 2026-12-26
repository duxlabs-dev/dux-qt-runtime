import QtQuick

Item {
    id: box
    Behavior on x {
        id: b
        NumberAnimation {
            duration: 0
            onStarted: console.log("start")
            onFinished: console.log("finish")
            onRunningChanged: console.log("running", running)
        }
    }
    Component.onCompleted: {
        console.log(b.targetProperty.name, b.targetProperty.object === box, b.targetValue)
        x = 33
        console.log(x, b.targetValue)
        Qt.quit()
    }
}
