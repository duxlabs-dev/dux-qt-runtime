import QtQuick

Item {
    x: 5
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
        console.log("initial", x)
        x = 50
        console.log("set", x, behavior.targetValue)
    }
}
