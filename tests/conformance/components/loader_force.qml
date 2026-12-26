import QtQuick

Item {
    Loader {
        id: loader
        asynchronous: true
        sourceComponent: Item { width: 9; Component.onCompleted: console.log("content") }
        onLoaded: console.log("loaded")
    }

    Component.onCompleted: {
        console.log("before", loader.status)
        loader.asynchronous = false
        console.log("after", loader.status, loader.item.width)
        Qt.quit()
    }
}
