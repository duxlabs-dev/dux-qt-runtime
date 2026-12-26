import QtQuick

Item {
    id: root
    property int size: 5
    Loader {
        id: l
        active: false
        width: root.size
        sourceComponent: Item {
            id: inner
            property real copy: width
            Behavior on copy {
                id: b
                NumberAnimation {
                    duration: 0
                    Component.onCompleted: console.log("made", b.targetValue)
                    onRunningChanged: console.log("run", running)
                }
            }
            Component.onCompleted: console.log("complete", width, copy, !!b.animation)
        }
        onLoaded: { console.log("load", item.copy); root.size++ }
    }
    Component.onCompleted: {
        l.active = true
        console.log("last", l.item.copy)
        Qt.quit()
    }
}
