import QtQuick

Window {
    id: win
    visible: false
    property int source: 5
    Item {
        id: box
        visible: false
        x: win.source
        Behavior on x {
            id: b
            NumberAnimation {
                duration: 1000
                Component.onCompleted: console.log("made", win.visible, box.visible)
                onRunningChanged: console.log("run", running)
            }
        }
    }
    Component.onCompleted: {
        console.log("complete", box.x, !!b.animation)
        Qt.callLater(() => {
            source++
            console.log("after", box.x, b.targetValue, !!b.animation)
            Qt.quit()
        })
    }
}
