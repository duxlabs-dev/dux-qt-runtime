import QtQuick
import QtQuick.Controls

Window {
    id: win
    width: 400; height: 300; visible: true
    ScrollBar { id: bar; size: 0.25; position: 0.5; stepSize: 0.125 }
    Timer {
        interval: 65; running: true
        onTriggered: {
            console.log(bar.position, bar.visualPosition, bar.visualSize)
            bar.increase()
            bar.increase()
            bar.increase()
            console.log(bar.position)
            bar.position = -0.1
            console.log(bar.position, bar.visualPosition, bar.visualSize)
            Qt.quit()
        }
    }
}
