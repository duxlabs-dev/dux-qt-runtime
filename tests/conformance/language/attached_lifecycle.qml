import QtQuick

Item {
    Item {
        id: child
        Component.onCompleted: console.log("child")
        Component.onDestruction: console.log("destroy child")
    }
    Component.onDestruction: console.log("destroy root")

    Component.onCompleted: {
        console.log("root")
        Qt.quit()
    }
}
