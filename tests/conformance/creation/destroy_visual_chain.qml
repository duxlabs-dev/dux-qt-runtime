import QtQuick

Item {
    id: outer
    property bool watching: false
    Component {
        id: factory
        Item {
            id: branch
            onParentChanged: if (outer.watching) console.log("branch parent", !!parent)
            onVisibleChanged: if (outer.watching) console.log("branch visible", visible)
            Component.onDestruction: console.log("branch ends", parent === outer, visible)
            Item {
                onParentChanged: if (outer.watching) console.log("leaf parent", !!parent)
                onVisibleChanged: if (outer.watching) console.log("leaf visible", visible)
                Component.onDestruction: console.log("leaf ends", parent === branch, visible)
            }
        }
    }
    Component.onCompleted: {
        let branch = factory.createObject(outer)
        watching = true
        branch.destroy()
    }
    Timer { running: true; interval: 40; onTriggered: { console.log("left", outer.children.length); Qt.quit() } }
}
