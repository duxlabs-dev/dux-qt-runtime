import QtQuick

Item {
    Loader {
        id: host
        visible: false
        sourceComponent: Item {
            property int n: 9
            Component.onCompleted: console.log("child", n, host.visible)
        }
        onItemChanged: console.log("item", !!item)
        onLoaded: console.log("loaded", item.n)
        onStatusChanged: console.log("status", status)
        Component.onCompleted: console.log("loader", !!item)
    }
    Component.onCompleted: {
        const first = host.item
        host.active = false
        console.log("off", !!host.item, host.progress)
        host.active = true
        const factory = host.sourceComponent
        console.log("again", first !== host.item, factory === host.sourceComponent)
        Qt.quit()
    }
}
