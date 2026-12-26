import QtQuick

Item {
    Component { id: first; Item { Component.onDestruction: console.log("destroy first") } }
    Component { id: second; Item { Component.onCompleted: console.log("second") } }
    Loader { id: loader; sourceComponent: first; onLoaded: console.log("loaded") }

    Component.onCompleted: {
        console.log("switch")
        loader.sourceComponent = second
        console.log("switched")
        Qt.callLater(Qt.quit)
    }
}
