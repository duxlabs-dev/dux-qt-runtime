import QtQuick
import QtQuick.Controls.Material

Window {
    id: win
    visible: true
    width: 240
    height: 160
    property bool done: false

    Popup {
        id: popup
        width: 60
        height: 40
        closePolicy: Popup.NoAutoClose
        onOpened: {
            console.log("opened", visible, opened, scale, opacity)
            Qt.callLater(close)
        }
        onClosed: {
            console.log("closed", visible, opened, scale, opacity)
            win.done = true
        }
    }

    Popup {
        id: instant
        enter: null
        exit: null
    }

    Component.onCompleted: {
        instant.open()
        console.log("instant", instant.visible, instant.opened, instant.scale, instant.opacity)
        instant.close()
        popup.open()
        console.log("opening", popup.visible, popup.opened, popup.scale, popup.opacity)
    }
}
