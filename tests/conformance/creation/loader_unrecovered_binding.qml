import QtQuick

Item {
    property bool done: false
    Timer { id: stopper; interval: 10; onTriggered: parent.done = true }
    Loader {
        id: loader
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
            // Leave the missing input alone.
        }
        onLoaded: console.log("loaded", item.barY)
    }
    Timer {
        running: true
        interval: 5
        onTriggered: {
            loader.active = true
            stopper.start()
        }
    }
}
