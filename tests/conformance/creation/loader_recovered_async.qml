import QtQuick

Item {
    property bool done: false
    Loader {
        id: loader
        asynchronous: true
        active: false
        sourceComponent: Item {
            property var axis: null
            property var bounds: {
                console.log("evaluate", !!axis)
                return { y: axis.edge }
            }
            property real barY: bounds.y
            Component.onCompleted: console.log("complete", !!axis)
        }
        onItemChanged: if (item) {
            console.log("forward")
            item.axis = { edge: 7 }
        }
        onLoaded: { console.log("loaded", item.barY); parent.done = true }
    }
    Timer {
        running: true
        interval: 5
        onTriggered: {
            loader.active = true
        }
    }
}
