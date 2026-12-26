import QtQuick

Item {
    Repeater {
        model: 3
        onCountChanged: console.log("count", count)
        onItemAdded: (i, item) => console.log("added", i, item.index)
        delegate: Item {
            required property int index
            onIndexChanged: console.log("index", index)
            Component.onCompleted: console.log("completed", index)
            Component.onDestruction: console.log("destroy", index)
        }
    }

    Component.onCompleted: {
        console.log("root")
        Qt.quit()
    }
}
