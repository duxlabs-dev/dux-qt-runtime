import QtQuick
import QtQuick.Controls.Basic

Window {
    width: 200; height: 200; visible: true

    Popup {
        id: popup
        width: 50; height: 50
        enter: Transition { id: enter; NumberAnimation { property: "opacity"; from: 0; to: 1; duration: 0 } }
        exit: Transition { id: exit; NumberAnimation { property: "opacity"; from: 1; to: 0; duration: 60 } }
        onOpened: {
            console.log("opened")
            close()
        }
        onClosed: {
            console.log("closed")
            after.start()
        }
    }
    Timer {
        id: after
        interval: 40
        onTriggered: {
            console.log("after", exit.running)
            Qt.quit()
        }
    }
    Timer {
        interval: 20; running: true
        onTriggered: {
            popup.open()
            console.log("open", exit.running)
        }
    }
}
