import QtQuick
import QtQuick.Controls
import QtQuick.Window

Window {
    id: root
    width: 200; height: 100
    visible: true
    Popup {
        id: p
        parent: Overlay.overlay
        onAboutToShow: console.log("about to show")
        onAboutToHide: console.log("about to hide")
        onOpened: console.log("opened")
        onClosed: console.log("closed")
        contentItem: Item {
            id: inner
            readonly property var win: Window.window
            onWinChanged: console.log("window", win === root, "visible", visible)
            onVisibleChanged: console.log("visible", visible, "window", win === root)
        }
    }
    Component.onCompleted: {
        console.log("by visible")
        p.visible = true
        p.visible = false
        console.log("by call")
        p.open()
        p.close()
        Qt.callLater(Qt.quit)
    }
}
