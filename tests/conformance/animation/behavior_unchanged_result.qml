import QtQuick

Item {
    id: root
    property int src: 0
    opacity: src > 1 ? 0.5 : 0
    Behavior on opacity {
        id: b
        onTargetValueChanged: console.log("target", targetValue)
        NumberAnimation {
            duration: 1000
            Component.onCompleted: console.log("made", b.targetValue)
            onRunningChanged: console.log("running", running)
        }
    }
    Component.onCompleted: {
        console.log("initial", opacity, b.targetValue)
        src++
        console.log("same", opacity, !!b.animation)
        src++
        console.log("different", opacity, !!b.animation)
        Qt.quit()
    }
}
