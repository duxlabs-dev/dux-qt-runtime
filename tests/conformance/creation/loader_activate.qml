import QtQuick

Item {
    Loader {
        id: load
        active: false
        sourceComponent: Item { Component.onCompleted: console.log("content") }
        onLoaded: console.log("loaded")
        onStatusChanged: console.log("status", status)
    }

    Component.onCompleted: {
        console.log(load.item)
        load.active = true
        console.log(!!load.item)
        load.active = false
        console.log(load.item)
        Qt.quit()
    }
}
