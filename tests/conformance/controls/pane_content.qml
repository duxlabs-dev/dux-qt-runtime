import QtQuick
import QtQuick.Controls

Window {
    id: win
    width: 400; height: 300; visible: true
    Pane {
        id: pane; padding: 5
        contentItem: Item { implicitWidth: 60; implicitHeight: 24 }
        background: Item { implicitWidth: 20; implicitHeight: 15 }
    }
    Timer {
        interval: 65; running: true
        onTriggered: {
            console.log(pane.implicitWidth, pane.implicitHeight, pane.contentWidth, pane.contentHeight)
            Qt.quit()
        }
    }
}
