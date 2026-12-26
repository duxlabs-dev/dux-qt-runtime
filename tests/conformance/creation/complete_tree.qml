import QtQuick

Item {
    Item {
        Component.onCompleted: console.log("a")
        Item { Component.onCompleted: console.log("a.1") }
        Item { Component.onCompleted: console.log("a.2") }
    }
    Item {
        Component.onCompleted: console.log("b")
        Item { Component.onCompleted: console.log("b.1") }
    }

    Component.onCompleted: {
        console.log("root")
        Qt.quit()
    }
}
