import QtQuick
import QtQuick.Controls

Window {
    id: win
    width: 400; height: 300; visible: true
    Control {
        id: box; width: 100; height: 40
        LayoutMirroring.enabled: true; leftPadding: 3; rightPadding: 8
        contentItem: Item { implicitWidth: 30; implicitHeight: 12 }
        background: Item { implicitWidth: 40; implicitHeight: 20 }
    }
    Timer {
        interval: 65; running: true
        onTriggered: {
            console.log(box.availableWidth, box.availableHeight, box.mirrored)
            console.log(box.contentItem.x, box.contentItem.y, box.contentItem.width, box.contentItem.height)
            console.log(box.background.x, box.background.y, box.background.width, box.background.height)
            console.log(box.implicitWidth, box.implicitHeight, box.implicitContentWidth, box.implicitBackgroundHeight)
            Qt.quit()
        }
    }
}
