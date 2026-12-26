import Quickshell
import QtQuick
import QtQuick.Controls

FloatingWindow {
    id: win
    implicitWidth: 320
    implicitHeight: 240
    visible: true
    Timer {
        id: finish
        interval: 250
        onTriggered: {
            console.log("TRACE end", popup.height, body.height)
            Qt.quit()
        }
    }
    Popup {
        id: popup
        parent: Overlay.overlay
        width: parent?.width ?? 0
        height: parent?.height ?? 0
        padding: 0
        contentItem: Item {
            id: body
            property bool fits: height >= 20
            opacity: fits ? 0 : 1
            Behavior on opacity {
                id: b
                NumberAnimation {
                    duration: 0
                    Component.onCompleted: console.log("TRACE made")
                }
            }
            Component.onCompleted: console.log("TRACE body", popup.height, height, fits, !!b.animation)
        }
    }
    Component.onCompleted: {
        console.log("TRACE window", popup.height, body.height)
        Qt.callLater(function() {
            console.log("TRACE later", popup.height, body.height)
            finish.start()
        })
    }
}
