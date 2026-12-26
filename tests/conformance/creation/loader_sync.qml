import QtQuick

Item {
    Loader {
        id: loader
        onLoaded: console.log("loaded")
        onItemChanged: console.log("item", !!item)
        onStatusChanged: console.log("status", status)
        sourceComponent: Item {
            Component.onCompleted: console.log("content")
            Component.onDestruction: console.log("destroy")
        }
    }

    Component.onCompleted: {
        console.log("root", loader.status, !!loader.item)
        Qt.quit()
    }
}
