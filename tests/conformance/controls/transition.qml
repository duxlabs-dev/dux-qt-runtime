import QtQuick
import QtQuick.Controls

Window {
    visible: true; width: 120; height: 80
    Popup {
        id: popup
        enter: Transition { PauseAnimation { duration: 30 } }
        exit: Transition { PauseAnimation { duration: 30 } }
        onAboutToShow: console.log("show", visible, opened)
        onOpened: {
            console.log("opened", visible, opened)
            Qt.callLater(close)
        }
        onAboutToHide: console.log("hide", visible, opened)
        onClosed: {
            console.log("closed", visible, opened)
            Qt.quit()
        }
    }
    Component.onCompleted: { popup.open(); console.log("returned", popup.visible, popup.opened) }
}
