import QtQuick

Item {
    Instantiator {
        model: 3
        onObjectAdded: (i, obj) => console.log("added", i)
        onCountChanged: console.log("count", count)
        delegate: QtObject {
            required property int index
            Component.onCompleted: console.log("completed", index)
            Component.onDestruction: console.log("destroy", index)
        }
    }

    Component.onCompleted: {
        console.log("root")
        Qt.quit()
    }
}
