import QtQuick
Item {
    Repeater {
        model: 1
        Item { Component.onCompleted: child.x = 7 }
    }
    Item {
        id: child
        Behavior on x {
            id: b
            NumberAnimation {
                duration: 500
                Component.onCompleted: console.log("made")
            }
        }
    }
    Component.onCompleted: {
        console.log(child.x, b.targetValue, !!b.animation)
        Qt.quit()
    }
}
