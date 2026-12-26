import QtQuick

Item {
    Item {
        id: host
        Item { id: child; onVisibleChanged: console.log("child", visible) }
        onVisibleChanged: console.log("host", visible)
    }

    Component.onCompleted: {
        host.visible = false
        child.visible = true
        console.log(child.visible)
        host.visible = true
        child.visible = false
        host.visible = false
        host.visible = true
        console.log(child.visible)
        Qt.quit()
    }
}
