import QtQuick
import QtQuick.Controls

Window {
    id: win
    width: 400; height: 300; visible: true
    Slider { id: slider; from: 0; to: 10; value: 3; stepSize: 2; snapMode: Slider.SnapAlways }
    Timer {
        interval: 65; running: true
        onTriggered: {
            console.log(slider.value, slider.position, slider.visualPosition, slider.valueAt(0.35))
            slider.increase()
            console.log(slider.value)
            slider.value = 23
            console.log(slider.value, slider.position)
            Qt.quit()
        }
    }
}
