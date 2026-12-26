import QtQuick
import QtQuick.Controls

Window {
    id: win
    width: 400; height: 300; visible: true
    Flickable {
        id: area; width: 100; height: 80; contentWidth: 100; contentHeight: 320
        ScrollBar.vertical: ScrollBar { id: bar }
    }
    Timer {
        interval: 65; running: true
        onTriggered: {
            console.log(bar.size, bar.position)
            area.contentY = 80
            console.log(bar.position)
            bar.position = 0.5
            console.log(area.contentY)
            Qt.quit()
        }
    }
}
