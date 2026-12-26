import QtQuick

Item {
    Component {
        id: make
        Item {
            Component.onDestruction: console.log("destroy", objectName)
            Item { Component.onDestruction: console.log("nested") }
        }
    }
    Timer { interval: 30; running: true; onTriggered: { console.log("timer"); Qt.quit() } }

    Component.onCompleted: {
        let obj = make.createObject(this, {objectName: "temporary"})
        obj.destroy()
        console.log("requested", obj.objectName)
    }
}
