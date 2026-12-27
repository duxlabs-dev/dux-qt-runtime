import QtQuick

Item {
    Item {
        id: host
        Item { id: child; onEnabledChanged: console.log("child", enabled) }
        onEnabledChanged: console.log("host", enabled)
    }

    Component.onCompleted: {
        host.enabled = false
        child.enabled = true
        console.log(child.enabled)
        host.enabled = true
        child.enabled = false
        host.enabled = false
        host.enabled = true
        console.log(child.enabled)
        Qt.quit()
    }
}
