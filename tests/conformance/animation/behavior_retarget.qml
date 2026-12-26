import QtQuick

Item {
    Behavior on x {
        id: behavior
        NumberAnimation {
            duration: 32
            onRunningChanged: {
                console.log("running", running)
                if (!running) { console.log("end", x); Qt.quit() }
            }
        }
    }

    Component.onCompleted: {
        x = 20
        x = 60
        console.log(x, behavior.targetValue)
    }
}
