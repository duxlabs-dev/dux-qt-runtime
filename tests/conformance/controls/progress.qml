import QtQuick
import QtQuick.Controls

Window {
    id: win
    width: 400; height: 300; visible: true
    ProgressBar { id: bar; from: 2; to: 10; value: 4 }
    Timer {
        interval: 65; running: true
        onTriggered: {
            console.log(bar.value, bar.position, bar.visualPosition)
            bar.value = 11
            console.log(bar.value, bar.position)
            bar.indeterminate = true
            console.log(bar.position)
            Qt.quit()
        }
    }
}
