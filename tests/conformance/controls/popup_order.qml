import QtQuick
import QtQuick.Controls

Window {
    id: win
    width: 400; height: 300; visible: true
    Popup {
        id: popup; width: 80; height: 40
        enter: Transition {}
        exit: Transition {}
        onAboutToShow: console.log("show", visible, opened)
        onOpened: console.log("opened", visible, opened)
        onAboutToHide: console.log("hide", visible, opened)
        onClosed: console.log("closed", visible, opened)
    }
    Timer {
        interval: 65; running: true
        onTriggered: {
            popup.open()
            console.log("after open", popup.visible, popup.opened)
            popup.close()
            console.log("after close", popup.visible, popup.opened)
            Qt.quit()
        }
    }
}
