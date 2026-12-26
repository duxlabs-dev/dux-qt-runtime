import QtQuick

Item {
    Item {
        id: track
        width: handle.x - 4
        visible: width > 0
        enabled: handle.enabled
        Item { id: child }
    }
    Item { id: handle; x: 28; enabled: false }
    Component.onCompleted: {
        console.log(track.width, child.visible, child.enabled)
        handle.x = 2
        handle.enabled = true
        console.log(track.width, child.visible, child.enabled)
        Qt.quit()
    }
}
