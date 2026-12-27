import QtQuick
import QtQuick.Controls

Window {
    id: win
    width: 400; height: 300; visible: true
    Dialog {
        id: dialog; width: 100; height: 80
        enter: Transition {}
        exit: Transition {}
        onAccepted: console.log("accepted", result)
        onRejected: console.log("rejected", result)
        onClosed: console.log("closed", result)
    }
    Timer {
        interval: 65; running: true
        onTriggered: {
            dialog.open()
            dialog.accept()
            dialog.open()
            dialog.reject()
            console.log(dialog.result)
            Qt.quit()
        }
    }
}
