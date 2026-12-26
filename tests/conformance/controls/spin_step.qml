import QtQuick
import QtQuick.Controls

Window {
    id: win
    width: 400; height: 300; visible: true
    SpinBox {
        id: box; from: 0; to: 5; value: 4
        stepSize: 3
        onValueModified: console.log("modified", value)
    }
    Timer {
        interval: 65; running: true
        onTriggered: {
            box.increase()
            console.log(box.value, box.up.indicator.enabled)
            box.increase()
            console.log(box.value)
            box.decrease()
            console.log(box.value)
            Qt.quit()
        }
    }
}
