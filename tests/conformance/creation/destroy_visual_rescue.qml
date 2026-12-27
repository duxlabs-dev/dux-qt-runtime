import QtQuick

Item {
    id: outer
    property bool watching: false
    Component {
        id: factory
        Item {
            Component.onDestruction: { console.log("rescue"); guest.parent = outer }
        }
    }
    Item {
        id: guest
        onParentChanged: if (outer.watching) console.log("guest parent", !!parent)
        onVisibleChanged: if (outer.watching) console.log("guest visible", visible)
    }
    Component.onCompleted: {
        let host = factory.createObject(outer)
        guest.parent = host
        watching = true
        host.destroy()
    }
    Timer { running: true; interval: 40; onTriggered: { console.log("alive", !!guest, guest.parent === outer, guest.visible); Qt.quit() } }
}
