import QtQuick

Item {
    Loader {
        id: loader
        active: false
        sourceComponent: Item {
            required property int amount
            Component.onCompleted: console.log("completed", amount)
        }
        onLoaded: console.log("loaded")
    }
    Component.onCompleted: {
        loader.active = true
        console.log("returned", loader.status, !!loader.item)
        Qt.quit()
    }
}
