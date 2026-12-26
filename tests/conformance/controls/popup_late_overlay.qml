import QtQuick
import QtQuick.Controls.Basic

Item {
    Window { id: win; transientParent: null; visible: true; width: 320; height: 160 }
    Item {
        id: host
        width: 140; height: 100
        Popup { id: other; parent: null }
        Popup {
            id: dialog
            parent: Overlay.overlay
            width: parent?.width ?? 0
            height: parent?.height ?? 0
            padding: 0
            enter: Transition {}
            exit: Transition {}
        }
    }

    function report() {
        console.log(other.parent === host, !!dialog.Overlay.overlay, dialog.parent === host, dialog.parent === win.Overlay.overlay, dialog.visible, dialog.opened)
    }

    Timer { interval: 30; running: true; onTriggered: run() }
    function run() {
        report()
        host.parent = win.contentItem
        report()
        dialog.open()
        report()
        win.width = 360
        win.height = 200
        ready.start()
    }
    Timer { id: ready; interval: 60; onTriggered: finish() }
    function finish() {
        console.log(dialog.width, dialog.height)
        dialog.close()
        report()
        Qt.quit()
    }
}
