import QtQuick
import QtQuick.Controls

Window {
    id: win
    width: 400; height: 300; visible: true
    RangeSlider { id: slider; from: 0; to: 10; first.value: 3; second.value: 7 }
    Timer {
        interval: 65; running: true
        onTriggered: {
            console.log(slider.first.position, slider.second.position)
            slider.first.value = 9
            console.log(slider.first.value, slider.second.value)
            slider.setValues(8, 2)
            console.log(slider.first.value, slider.second.value)
            Qt.quit()
        }
    }
}
