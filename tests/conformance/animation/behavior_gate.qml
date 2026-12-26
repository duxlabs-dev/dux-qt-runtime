import QtQuick

Item {
    id: root
    property bool gate: false
    property int source: 3
    x: source
    Behavior on x {
        id: b
        enabled: root.gate
        onTargetValueChanged: console.log("target", targetValue, enabled)
        NumberAnimation {
            duration: 1000
            Component.onCompleted: console.log("made", b.targetValue)
            onRunningChanged: console.log("running", running)
        }
    }
    Component.onCompleted: {
        console.log("initial", x, b.targetValue, !!b.animation)
        source = 4
        console.log("off", x, b.targetValue, !!b.animation)
        gate = true
        source = 7
        console.log("on", x, b.targetValue, !!b.animation)
        gate = false
        source = 9
        console.log("end", x)
        Qt.quit()
    }
}
