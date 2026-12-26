import QtQuick
import QtQuick.Layouts

RowLayout {
    id: row
    width: 100
    height: 20
    Item {
        id: child
        Layout.fillWidth: true
        implicitWidth: 10
        Behavior on width {
            id: b
            NumberAnimation {
                duration: 1000
                Component.onCompleted: console.log("made", b.targetValue)
                onRunningChanged: console.log("run", running)
            }
        }
    }
    Component.onCompleted: {
        ensurePolished()
        console.log("initial", child.width, !!b.animation, b.targetValue)
        width = 150
        ensurePolished()
        console.log("after", child.width, !!b.animation, b.targetValue)
        Qt.quit()
    }
}
