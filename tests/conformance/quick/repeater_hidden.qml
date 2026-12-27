import QtQuick

Item {
    visible: false
    Repeater {
        id: repeat
        model: 2
        onItemAdded: (i, o) => console.log("added", i, o.visible)
        delegate: Item {
            required property int index
            Component.onCompleted: console.log("made", index, visible)
        }
        Component.onCompleted: console.log("repeater", count)
    }
    Component.onCompleted: {
        console.log("root", repeat.count, !!repeat.itemAt(0))
        visible = true
        console.log("shown", repeat.itemAt(1).visible)
        Qt.quit()
    }
}
