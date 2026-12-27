import QtQuick

Item {
    Component.onDestruction: console.log("root")
    Item {
        Component.onDestruction: console.log("a")
        Item { Component.onDestruction: console.log("a.1") }
        Item { Component.onDestruction: console.log("a.2") }
    }
    Item { Component.onDestruction: console.log("b") }

    Component.onCompleted: {
        console.log("ready")
        Qt.quit()
    }
}
