import QtQuick

Item {
    id: box; width: 120
    Item { id: child; width: 20; anchors.left: parent.left }
    states: State {
        name: "right"
        AnchorChanges { target: child; anchors.left: undefined; anchors.right: box.right }
    }
    transitions: Transition {
        AnchorAnimation { duration: 32 }
        onRunningChanged: { console.log(running, child.x); if (!running) Qt.quit() }
    }

    Component.onCompleted: {
        state = "right"
    }
}
