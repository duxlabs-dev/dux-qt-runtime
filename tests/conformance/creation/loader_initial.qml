import QtQuick

Item {
    Loader {
        id: loader
        active: false
        onLoaded: console.log("loaded", item.amount)
    }

    Component.onCompleted: {
        loader.setSource("loader_initial/Part.qml", {amount: 9})
        console.log("inactive", loader.item)
        loader.active = true
        console.log("active", loader.status)
        Qt.quit()
    }
}
