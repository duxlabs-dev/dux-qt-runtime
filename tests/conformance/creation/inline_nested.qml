import QtQuick

Item {
    component Panel: Item {
        Item { Component.onCompleted: console.log("leaf", parent.objectName) }
        Component.onCompleted: console.log("panel", objectName)
    }
    Panel { objectName: "a" }
    Panel { objectName: "b" }

    Component.onCompleted: {
        console.log("root")
        Qt.quit()
    }
}
