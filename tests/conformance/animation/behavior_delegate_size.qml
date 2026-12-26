import QtQuick

Item {
    id: root
    property int side: 10
    Repeater {
        id: r
        model: 2
        delegate: Rectangle {
            required property int index
            width: root.side
            height: root.side
            radius: Math.min(width, height) / 2
            Behavior on radius {
                id: b
                NumberAnimation {
                    duration: 0
                    Component.onCompleted: console.log("made", index, b.targetValue)
                    onRunningChanged: console.log("run", index, running)
                }
            }
            Component.onCompleted: console.log("complete", index, radius, b.targetValue)
        }
    }
    Component.onCompleted: {
        console.log("root")
        side = 16
        console.log("after", r.itemAt(0).radius)
        Qt.quit()
    }
}
