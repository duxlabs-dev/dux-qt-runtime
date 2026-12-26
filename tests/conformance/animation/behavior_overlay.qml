import QtQuick
import QtQuick.Controls

ApplicationWindow {
    id: win
    width: 320
    height: 240
    visible: true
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
                    Component.onCompleted: console.log("made")
                }
            }
            Component.onCompleted: console.log("body", popup.height, height, fits, !!b.animation)
        }
    }
    Component.onCompleted: {
        console.log("window", popup.height, body.height)
        Qt.callLater(function() {
            console.log("later", popup.height, body.height)
            Qt.quit()
        })
    }
}
