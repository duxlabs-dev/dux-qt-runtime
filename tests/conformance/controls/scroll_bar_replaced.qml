import QtQuick
import QtQuick.Controls.Basic
Item {
    width: 100; height: 100
    property bool done: false
    Flickable {
        id: view
        anchors.fill: parent
        contentHeight: 10000
        ScrollBar.vertical: first
        onMovementEnded: {
            console.log("ended", first.active, second.active)
            parent.done = true
        }
    }
    ScrollBar { id: first; onActiveChanged: console.log("first", active) }
    ScrollBar { id: second; onActiveChanged: console.log("second", active) }
    Component.onCompleted: {
        view.ScrollBar.vertical = second
        view.flick(0, -500)
        console.log("flicked", first.active, second.active)
    }
}
