import QtQuick

Item {
    id: root
    property int src: 8
    x: src * 2
    onXChanged: console.log("changed")
    Behavior on x {
        id: b
        onTargetValueChanged: console.log("target", targetValue)
        NumberAnimation {
            duration: 0
            Component.onCompleted: console.log("made")
            onRunningChanged: console.log("run", running)
        }
    }
    Item {
        property int first: { root.src = 9; return root.x }
    }
    Component.onCompleted: {
        console.log("completed", x, !!b.animation, b.targetValue)
        Qt.quit()
    }
}
