import QtQuick

Item {
    Item { id: a; x: 10; Item { id: child; x: 4 } }
    Item { id: mid; x: 20 }
    Item { id: dest; x: 30 }
    states: State {
        name: "moved"
        ParentChange { target: child; parent: dest; x: 50 }
    }
    transitions: Transition {
        ParentAnimation {
            via: mid
            NumberAnimation { property: "x"; duration: 32 }
        }
        onRunningChanged: {
            console.log(running, child.parent === mid, child.parent === dest, child.x)
            if (!running) Qt.quit()
        }
    }
    Component.onCompleted: state = "moved"
}
