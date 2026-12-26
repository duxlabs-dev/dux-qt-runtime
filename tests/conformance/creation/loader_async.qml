import QtQuick

Window {
    visible: true
    width: 80; height: 80
    Loader {
        id: load
        asynchronous: true
        source: "loader_async/Part.qml"
        onLoaded: { console.log("loaded", item.width); Qt.quit() }
        onStatusChanged: console.log("status", status)
    }
    Component.onCompleted: console.log("root", load.status)
}
